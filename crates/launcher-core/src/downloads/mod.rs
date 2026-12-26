use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::header::{CONTENT_RANGE, RANGE};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use sha1::{Digest as Sha1Digest, Sha1};
use sha2::Sha256;
use tokio::fs::{self, File, OpenOptions};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, Mutex as AsyncMutex, Semaphore};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::error::{LauncherError, Result};

/// Supported cryptographic checksum formats for verified downloads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Checksum {
    Sha1(String),
    Sha256(String),
}

impl Checksum {
    pub fn expected_hex(&self) -> &str {
        match self {
            Self::Sha1(h) | Self::Sha256(h) => h,
        }
    }
}

/// Specification for a single file download task.
#[derive(Debug, Clone)]
pub struct DownloadTask {
    pub url: String,
    pub destination: PathBuf,
    pub checksum: Option<Checksum>,
    pub expected_size: Option<u64>,
    pub label: String,
}

/// Live batch download telemetry emitted to the UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub operation: String,
    pub total_files: usize,
    pub completed_files: usize,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub current_file: String,
}

/// Aggregate token-bucket style scheduler shared by every concurrent download stream.
///
/// A limit of `0` KB/s disables throttling. Each received chunk reserves a time window
/// (`bytes / rate`) and waits for it before more data is fetched, so several parallel
/// streams together never exceed the configured global limit.
#[derive(Debug)]
struct RateLimiter {
    kbps: AtomicU32,
    next_slot: AsyncMutex<Instant>,
}

impl RateLimiter {
    fn new() -> Self {
        Self {
            kbps: AtomicU32::new(0),
            next_slot: AsyncMutex::new(Instant::now()),
        }
    }

    fn set_kbps(&self, kbps: Option<u32>) {
        self.kbps.store(kbps.unwrap_or(0), Ordering::Relaxed);
    }

    fn kbps(&self) -> Option<u32> {
        match self.kbps.load(Ordering::Relaxed) {
            0 => None,
            value => Some(value),
        }
    }

    async fn consume(&self, bytes: usize, cancel: &CancellationToken) -> Result<()> {
        let kbps = self.kbps.load(Ordering::Relaxed);
        if kbps == 0 || bytes == 0 {
            return Ok(());
        }
        let bytes_per_sec = f64::from(kbps) * 1024.0;
        let wait = {
            let mut next = self.next_slot.lock().await;
            let now = Instant::now();
            let start = (*next).max(now);
            let finish = start + Duration::from_secs_f64(bytes as f64 / bytes_per_sec);
            *next = finish;
            finish.saturating_duration_since(now)
        };
        if !wait.is_zero() {
            tokio::select! {
                _ = cancel.cancelled() => return Err(LauncherError::Cancelled),
                _ = tokio::time::sleep(wait) => {}
            }
        }
        Ok(())
    }
}

/// Reusable asynchronous download engine with retries, resume, and hash verification.
#[derive(Clone)]
pub struct DownloadManager {
    client: Client,
    max_retries: u32,
    limiter: Arc<RateLimiter>,
    parallel_hash: Arc<AtomicBool>,
    hash_gate: Arc<AsyncMutex<()>>,
}

impl DownloadManager {
    /// Creates a new `DownloadManager` with a dedicated `User-Agent`.
    pub fn new(user_agent: impl Into<String>) -> Result<Self> {
        let client = Client::builder()
            .user_agent(user_agent.into())
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(180))
            .build()?;

        Ok(Self {
            client,
            max_retries: 3,
            limiter: Arc::new(RateLimiter::new()),
            parallel_hash: Arc::new(AtomicBool::new(true)),
            hash_gate: Arc::new(AsyncMutex::new(())),
        })
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    /// Applies the global download speed limit in KB/s (`None` = unlimited).
    pub fn set_bandwidth_limit_kbps(&self, kbps: Option<u32>) {
        self.limiter.set_kbps(kbps);
    }

    /// Returns the active global download speed limit in KB/s, if any.
    pub fn bandwidth_limit_kbps(&self) -> Option<u32> {
        self.limiter.kbps()
    }

    /// Enables parallel checksum hashing across download workers (`true`, default) or
    /// serializes hash verification through a single gate (`false`).
    pub fn set_parallel_hash_verification(&self, enabled: bool) {
        self.parallel_hash.store(enabled, Ordering::Relaxed);
    }

    /// Returns whether checksum verification runs in parallel across download workers.
    pub fn parallel_hash_verification(&self) -> bool {
        self.parallel_hash.load(Ordering::Relaxed)
    }

    /// Verifies a checksum honoring the parallel/sequential hashing policy.
    async fn verify_with_policy(&self, path: &Path, expected: &Checksum) -> Result<()> {
        if self.parallel_hash.load(Ordering::Relaxed) {
            verify_checksum(path, expected).await
        } else {
            let _guard = self.hash_gate.lock().await;
            verify_checksum(path, expected).await
        }
    }

    /// Cache check variant that routes checksum verification through the hashing policy.
    async fn is_cached_file_valid(&self, task: &DownloadTask) -> Result<bool> {
        let Ok(meta) = fs::metadata(&task.destination).await else {
            return Ok(false);
        };
        if !meta.is_file() {
            return Ok(false);
        }
        if let Some(size) = task.expected_size {
            if meta.len() != size {
                return Ok(false);
            }
        }
        if let Some(expected) = &task.checksum {
            return self
                .verify_with_policy(&task.destination, expected)
                .await
                .map(|()| true)
                .or(Ok(false));
        }
        Ok(true)
    }

    /// Downloads and verifies a single file, skipping if already valid on disk.
    pub async fn download_file(
        &self,
        task: &DownloadTask,
        cancel: &CancellationToken,
    ) -> Result<()> {
        if cancel.is_cancelled() {
            return Err(LauncherError::Cancelled);
        }

        if self.is_cached_file_valid(task).await? {
            return Ok(());
        }

        if let Some(parent) = task.destination.parent() {
            fs::create_dir_all(parent).await?;
        }

        let mut attempt: u32 = 0;
        loop {
            if cancel.is_cancelled() {
                return Err(LauncherError::Cancelled);
            }

            match self.download_once(task, cancel).await {
                Ok(()) => return Ok(()),
                Err(LauncherError::Cancelled) => return Err(LauncherError::Cancelled),
                Err(err) if attempt < self.max_retries && is_retryable(&err) => {
                    attempt += 1;
                    let backoff = Duration::from_millis(250 * 2u64.pow(attempt - 1));
                    tracing::warn!(
                        url = %task.url,
                        attempt,
                        error = %err,
                        "Retrying transient download failure"
                    );
                    tokio::select! {
                        _ = cancel.cancelled() => return Err(LauncherError::Cancelled),
                        _ = tokio::time::sleep(backoff) => {}
                    }
                }
                Err(err) => return Err(err),
            }
        }
    }

    /// Executes a batch of downloads concurrently, bounded by `concurrency`.
    pub async fn download_batch(
        &self,
        operation: &str,
        tasks: Vec<DownloadTask>,
        concurrency: usize,
        cancel: CancellationToken,
        progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
    ) -> Result<()> {
        let total_files = tasks.len();
        if total_files == 0 {
            return Ok(());
        }

        let total_bytes: u64 = tasks.iter().filter_map(|t| t.expected_size).sum();
        let completed_files = Arc::new(AtomicUsize::new(0));
        let downloaded_bytes = Arc::new(AtomicU64::new(0));
        let semaphore = Arc::new(Semaphore::new(concurrency.clamp(1, 32)));

        let mut join_set = tokio::task::JoinSet::new();

        for task in tasks {
            let permit = semaphore
                .clone()
                .acquire_owned()
                .await
                .map_err(|_| LauncherError::Cancelled)?;

            if cancel.is_cancelled() {
                drop(permit);
                join_set.abort_all();
                return Err(LauncherError::Cancelled);
            }

            let manager = self.clone();
            let cancel_child = cancel.clone();
            let completed_ref = Arc::clone(&completed_files);
            let bytes_ref = Arc::clone(&downloaded_bytes);
            let progress_ref = progress_tx.clone();
            let op_name = operation.to_string();

            join_set.spawn(async move {
                let _permit = permit;
                manager.download_file(&task, &cancel_child).await?;
                let done = completed_ref.fetch_add(1, Ordering::SeqCst) + 1;
                let file_bytes = match task.expected_size {
                    Some(sz) => sz,
                    None => fs::metadata(&task.destination)
                        .await
                        .map(|m| m.len())
                        .unwrap_or(0),
                };
                let total_dl = bytes_ref.fetch_add(file_bytes, Ordering::SeqCst) + file_bytes;

                if let Some(tx) = progress_ref {
                    let _ = tx.send(DownloadProgress {
                        operation: op_name,
                        total_files,
                        completed_files: done,
                        downloaded_bytes: total_dl,
                        total_bytes: total_bytes.max(total_dl),
                        current_file: task.label,
                    });
                }
                Ok::<(), LauncherError>(())
            });
        }

        while let Some(res) = join_set.join_next().await {
            match res {
                Ok(Ok(())) => {}
                Ok(Err(err)) => {
                    cancel.cancel();
                    join_set.abort_all();
                    return Err(err);
                }
                Err(join_err) => {
                    cancel.cancel();
                    join_set.abort_all();
                    return Err(LauncherError::TaskJoin(join_err));
                }
            }
        }

        Ok(())
    }

    async fn download_once(&self, task: &DownloadTask, cancel: &CancellationToken) -> Result<()> {
        let part_path = part_path_for(&task.destination);
        let existing_part_len = match fs::metadata(&part_path).await {
            Ok(meta) => meta.len(),
            Err(_) => 0,
        };

        let mut req = self.client.get(&task.url);
        let can_resume = existing_part_len > 0
            && task
                .expected_size
                .is_none_or(|expected| existing_part_len < expected);
        if can_resume {
            req = req.header(RANGE, format!("bytes={existing_part_len}-"));
        }

        let response = tokio::select! {
            _ = cancel.cancelled() => return Err(LauncherError::Cancelled),
            resp = req.send() => resp?,
        };

        let status = response.status();
        if status == StatusCode::RANGE_NOT_SATISFIABLE {
            let _ = fs::remove_file(&part_path).await;
            return Err(LauncherError::Validation(format!(
                "Range not satisfiable for {}",
                task.url
            )));
        }

        if !status.is_success() {
            return Err(LauncherError::Process(format!(
                "HTTP {} downloading {}",
                status, task.url
            )));
        }

        let append = status == StatusCode::PARTIAL_CONTENT
            && response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .is_some_and(|cr| cr.starts_with(&format!("bytes {existing_part_len}-")));

        let mut file = if append {
            OpenOptions::new().append(true).open(&part_path).await?
        } else {
            File::create(&part_path).await?
        };

        let mut stream = response.bytes_stream();
        loop {
            let next_chunk = tokio::select! {
                _ = cancel.cancelled() => {
                    drop(file);
                    return Err(LauncherError::Cancelled);
                }
                chunk = stream.next() => chunk,
            };

            match next_chunk {
                Some(Ok(bytes)) => {
                    if let Err(err) = self.limiter.consume(bytes.len(), cancel).await {
                        drop(file);
                        return Err(err);
                    }
                    file.write_all(&bytes).await?;
                }
                Some(Err(err)) => {
                    drop(file);
                    return Err(LauncherError::Http(err));
                }
                None => break,
            }
        }
        file.flush().await?;
        drop(file);

        if let Some(checksum) = &task.checksum {
            self.verify_with_policy(&part_path, checksum)
                .await
                .inspect_err(|_| {
                    let _ = std::fs::remove_file(&part_path);
                })?;
        }

        fs::rename(&part_path, &task.destination).await?;
        Ok(())
    }
}

fn part_path_for(dest: &Path) -> PathBuf {
    let mut os = dest.as_os_str().to_os_string();
    os.push(".part");
    PathBuf::from(os)
}

fn is_retryable(err: &LauncherError) -> bool {
    match err {
        LauncherError::Http(http_err) => {
            http_err.is_timeout() || http_err.is_connect() || http_err.is_body()
        }
        LauncherError::Process(msg) => msg.contains("HTTP 5") || msg.contains("HTTP 429"),
        LauncherError::ChecksumMismatch { .. } => true,
        _ => false,
    }
}

/// Checks if `path` exists and matches both optional checksum and expected byte length.
pub async fn is_file_valid(
    path: &Path,
    checksum: Option<&Checksum>,
    expected_size: Option<u64>,
) -> Result<bool> {
    let Ok(meta) = fs::metadata(path).await else {
        return Ok(false);
    };
    if !meta.is_file() {
        return Ok(false);
    }
    if let Some(size) = expected_size {
        if meta.len() != size {
            return Ok(false);
        }
    }
    if let Some(expected) = checksum {
        return Ok(verify_checksum(path, expected).await.is_ok());
    }
    Ok(true)
}

/// Computes and verifies a file's SHA-1 or SHA-256 checksum.
pub async fn verify_checksum(path: &Path, expected: &Checksum) -> Result<()> {
    let mut file = File::open(path).await?;
    let mut buf = vec![0u8; 64 * 1024];

    let actual = match expected {
        Checksum::Sha1(_) => {
            let mut hasher = Sha1::new();
            loop {
                let n = file.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            hex::encode(hasher.finalize())
        }
        Checksum::Sha256(_) => {
            let mut hasher = Sha256::new();
            loop {
                let n = file.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            hex::encode(hasher.finalize())
        }
    };

    let expected_hex = expected.expected_hex().to_ascii_lowercase();
    if actual != expected_hex {
        return Err(LauncherError::ChecksumMismatch {
            path: path.to_string_lossy().into_owned(),
            expected: expected_hex,
            actual,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use tempfile::tempdir;
    use tokio::net::TcpListener;

    async fn spawn_test_server<F>(handler: F) -> String
    where
        F: Fn(String, usize) -> (u16, Vec<(String, String)>, Vec<u8>) + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let counter = Arc::new(AtomicUsize::new(0));
        let handler = Arc::new(handler);

        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let idx = counter.fetch_add(1, Ordering::SeqCst);
                let handler = Arc::clone(&handler);
                tokio::spawn(async move {
                    let mut req_buf = [0u8; 2048];
                    let n = tokio::io::AsyncReadExt::read(&mut socket, &mut req_buf)
                        .await
                        .unwrap_or(0);
                    let req = String::from_utf8_lossy(&req_buf[..n]).to_string();
                    let (status, headers, body) = handler(req, idx);
                    let reason = match status {
                        200 => "OK",
                        206 => "Partial Content",
                        500 => "Internal Server Error",
                        _ => "Error",
                    };
                    let mut head = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Length: {}\r\nConnection: close\r\n",
                        body.len()
                    );
                    for (k, v) in headers {
                        head.push_str(&format!("{k}: {v}\r\n"));
                    }
                    head.push_str("\r\n");
                    let _ = socket.write_all(head.as_bytes()).await;
                    let _ = socket.write_all(&body).await;
                });
            }
        });

        format!("http://{addr}")
    }

    #[tokio::test]
    async fn downloads_verifies_and_skips_cached_file() {
        let payload = b"minecraft-client-bytes".to_vec();
        let expected_sha1 = hex::encode(Sha1::digest(&payload));
        let hits = Arc::new(AtomicUsize::new(0));
        let hits_srv = Arc::clone(&hits);
        let payload_srv = payload.clone();

        let base = spawn_test_server(move |_, _| {
            hits_srv.fetch_add(1, Ordering::SeqCst);
            (200, vec![], payload_srv.clone())
        })
        .await;

        let tmp = tempdir().unwrap();
        let dest = tmp.path().join("client.jar");
        let mgr = DownloadManager::new("aetheris-test/0.1").unwrap();
        let task = DownloadTask {
            url: format!("{base}/client.jar"),
            destination: dest.clone(),
            checksum: Some(Checksum::Sha1(expected_sha1)),
            expected_size: Some(payload.len() as u64),
            label: "client.jar".to_string(),
        };

        let cancel = CancellationToken::new();
        mgr.download_file(&task, &cancel).await.unwrap();
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert_eq!(fs::read(&dest).await.unwrap(), payload);

        // Second call should hit cache without touching server
        mgr.download_file(&task, &cancel).await.unwrap();
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn retries_transient_500_and_rejects_bad_checksum() {
        let good_payload = b"valid-data".to_vec();
        let good_sha1 = hex::encode(Sha1::digest(&good_payload));
        let good_srv = good_payload.clone();

        let base = spawn_test_server(move |req, idx| {
            if req.contains("/flaky") && idx == 0 {
                (500, vec![], b"oops".to_vec())
            } else if req.contains("/corrupt") {
                (200, vec![], b"tampered".to_vec())
            } else {
                (200, vec![], good_srv.clone())
            }
        })
        .await;

        let tmp = tempdir().unwrap();
        let mgr = DownloadManager::new("aetheris-test/0.1").unwrap();
        let cancel = CancellationToken::new();

        let flaky_dest = tmp.path().join("flaky.jar");
        mgr.download_file(
            &DownloadTask {
                url: format!("{base}/flaky"),
                destination: flaky_dest.clone(),
                checksum: Some(Checksum::Sha1(good_sha1.clone())),
                expected_size: Some(good_payload.len() as u64),
                label: "flaky.jar".to_string(),
            },
            &cancel,
        )
        .await
        .unwrap();
        assert_eq!(fs::read(&flaky_dest).await.unwrap(), good_payload);

        let corrupt_dest = tmp.path().join("corrupt.jar");
        let err = mgr
            .download_file(
                &DownloadTask {
                    url: format!("{base}/corrupt"),
                    destination: corrupt_dest.clone(),
                    checksum: Some(Checksum::Sha1(good_sha1)),
                    expected_size: None,
                    label: "corrupt.jar".to_string(),
                },
                &cancel,
            )
            .await
            .unwrap_err();
        assert!(matches!(err, LauncherError::ChecksumMismatch { .. }));
        assert!(!corrupt_dest.exists());
    }

    #[tokio::test]
    async fn resumes_from_partial_file_via_range_header() {
        let full = b"hello-resumed-world".to_vec();
        let expected_sha1 = hex::encode(Sha1::digest(&full));
        let full_srv = full.clone();

        let base = spawn_test_server(move |req, _| {
            if req.contains("Range: bytes=6-") {
                let slice = full_srv[6..].to_vec();
                (
                    206,
                    vec![(
                        "Content-Range".to_string(),
                        format!("bytes 6-{}/{}", full_srv.len() - 1, full_srv.len()),
                    )],
                    slice,
                )
            } else {
                (200, vec![], full_srv.clone())
            }
        })
        .await;

        let tmp = tempdir().unwrap();
        let dest = tmp.path().join("resumed.bin");
        fs::write(&part_path_for(&dest), &full[..6]).await.unwrap();

        let mgr = DownloadManager::new("aetheris-test/0.1").unwrap();
        mgr.download_file(
            &DownloadTask {
                url: format!("{base}/resumed.bin"),
                destination: dest.clone(),
                checksum: Some(Checksum::Sha1(expected_sha1)),
                expected_size: Some(full.len() as u64),
                label: "resumed.bin".to_string(),
            },
            &CancellationToken::new(),
        )
        .await
        .unwrap();

        assert_eq!(fs::read(&dest).await.unwrap(), full);
    }

    #[tokio::test]
    async fn applies_bandwidth_limit_and_sequential_hashing_policy() {
        let payload = vec![7u8; 24 * 1024];
        let payload_srv = payload.clone();
        let base = spawn_test_server(move |_, _| (200, vec![], payload_srv.clone())).await;

        let tmp = tempdir().unwrap();
        let mgr = DownloadManager::new("aetheris-test/0.1").unwrap();
        mgr.set_bandwidth_limit_kbps(Some(48));
        mgr.set_parallel_hash_verification(false);
        assert_eq!(mgr.bandwidth_limit_kbps(), Some(48));
        assert!(!mgr.parallel_hash_verification());

        let dest = tmp.path().join("throttled.bin");
        let task = DownloadTask {
            url: format!("{base}/throttled.bin"),
            destination: dest.clone(),
            checksum: Some(Checksum::Sha1(hex::encode(Sha1::digest(&payload)))),
            expected_size: Some(payload.len() as u64),
            label: "throttled.bin".to_string(),
        };
        let started = std::time::Instant::now();
        mgr.download_file(&task, &CancellationToken::new())
            .await
            .unwrap();
        let elapsed = started.elapsed();
        // 24 KiB at 48 KiB/s should take roughly half a second; allow generous CI slack.
        assert!(
            elapsed >= Duration::from_millis(300),
            "download finished too fast: {elapsed:?}"
        );
        assert_eq!(fs::read(&dest).await.unwrap(), payload);

        // Removing the limit and re-enabling parallel hashing keeps downloads working.
        mgr.set_bandwidth_limit_kbps(None);
        mgr.set_parallel_hash_verification(true);
        assert_eq!(mgr.bandwidth_limit_kbps(), None);
        assert!(mgr.parallel_hash_verification());

        let dest2 = tmp.path().join("unlimited.bin");
        let task2 = DownloadTask {
            url: format!("{base}/unlimited.bin"),
            destination: dest2.clone(),
            checksum: Some(Checksum::Sha1(hex::encode(Sha1::digest(&payload)))),
            expected_size: Some(payload.len() as u64),
            label: "unlimited.bin".to_string(),
        };
        mgr.download_file(&task2, &CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(fs::read(&dest2).await.unwrap(), payload);
    }
}
