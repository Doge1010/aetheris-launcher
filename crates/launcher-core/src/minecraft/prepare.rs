use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};

use tokio::fs;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::downloads::{Checksum, DownloadManager, DownloadProgress, DownloadTask};
use crate::error::Result;
use crate::filesystem::AppPaths;
use crate::minecraft::manifest::{AssetIndexJson, VersionMetadata};
use crate::minecraft::rules::{
    evaluate_rules, maven_to_path, resolve_native_classifier, RuleContext,
};

const RESOURCES_BASE_URL: &str = "https://resources.download.minecraft.net";
const LIBRARIES_BASE_URL: &str = "https://libraries.minecraft.net";

/// Verified paths and runtime metadata produced after preparing a Minecraft version.
#[derive(Debug, Clone)]
pub struct PreparedMinecraft {
    pub version_id: String,
    pub client_jar: PathBuf,
    pub classpath: Vec<PathBuf>,
    pub natives_dir: PathBuf,
    pub assets_dir: PathBuf,
    pub asset_index_id: String,
    pub logging_config: Option<(String, PathBuf)>,
    pub required_java_major: u32,
}

#[derive(Debug, Clone)]
struct NativeArchiveJob {
    jar_path: PathBuf,
    exclude: Vec<String>,
}

/// Downloads and verifies client JAR, libraries, assets, logging XML, and extracts natives.
pub async fn prepare_minecraft_files(
    paths: &AppPaths,
    downloader: &DownloadManager,
    metadata: &VersionMetadata,
    concurrency: usize,
    cancel: CancellationToken,
    progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
) -> Result<PreparedMinecraft> {
    let ctx = RuleContext::current(false, false);
    let version_dir = paths.versions_dir.join(&metadata.id);
    let natives_dir = version_dir.join("natives");
    let client_jar = version_dir.join(format!("{}.jar", metadata.id));

    let mut tasks = Vec::new();
    tasks.push(DownloadTask {
        url: metadata.downloads.client.url.clone(),
        destination: client_jar.clone(),
        checksum: Some(Checksum::Sha1(metadata.downloads.client.sha1.clone())),
        expected_size: Some(metadata.downloads.client.size),
        label: format!("{}.jar", metadata.id),
    });

    // Asset index JSON
    let index_path = paths
        .assets_dir
        .join("indexes")
        .join(format!("{}.json", metadata.asset_index.id));
    downloader
        .download_file(
            &DownloadTask {
                url: metadata.asset_index.url.clone(),
                destination: index_path.clone(),
                checksum: Some(Checksum::Sha1(metadata.asset_index.sha1.clone())),
                expected_size: Some(metadata.asset_index.size),
                label: format!("assets/{}.json", metadata.asset_index.id),
            },
            &cancel,
        )
        .await?;

    let index_bytes = fs::read(&index_path).await?;
    let asset_index: AssetIndexJson = serde_json::from_slice(&index_bytes)?;

    let mut seen_hashes = BTreeSet::new();
    for obj in asset_index.objects.values() {
        if obj.hash.len() < 2 || !seen_hashes.insert(obj.hash.clone()) {
            continue;
        }
        let prefix = &obj.hash[..2];
        let dest = paths
            .assets_dir
            .join("objects")
            .join(prefix)
            .join(&obj.hash);
        tasks.push(DownloadTask {
            url: format!("{RESOURCES_BASE_URL}/{prefix}/{}", obj.hash),
            destination: dest,
            checksum: Some(Checksum::Sha1(obj.hash.clone())),
            expected_size: Some(obj.size),
            label: format!("asset {}", &obj.hash[..8]),
        });
    }

    // Logging configuration XML
    let mut logging_config = None;
    if let Some(client_log) = metadata.logging.as_ref().and_then(|l| l.client.as_ref()) {
        let log_path = paths
            .assets_dir
            .join("log_configs")
            .join(&client_log.file.id);
        tasks.push(DownloadTask {
            url: client_log.file.url.clone(),
            destination: log_path.clone(),
            checksum: Some(Checksum::Sha1(client_log.file.sha1.clone())),
            expected_size: Some(client_log.file.size),
            label: client_log.file.id.clone(),
        });
        logging_config = Some((client_log.argument.clone(), log_path));
    }

    // Libraries + OS-specific natives
    let mut classpath = Vec::new();
    let mut seen_cp = BTreeSet::new();
    let mut native_jobs = Vec::new();

    for lib in &metadata.libraries {
        if !evaluate_rules(lib.rules.as_deref(), &ctx) {
            continue;
        }

        let exclude = lib
            .extract
            .as_ref()
            .map(|e| e.exclude.clone())
            .unwrap_or_else(|| vec!["META-INF/".to_string()]);

        if let Some(downloads) = &lib.downloads {
            if let Some(artifact) = &downloads.artifact {
                let rel_path = artifact
                    .path
                    .as_deref()
                    .map(PathBuf::from)
                    .unwrap_or(maven_to_path(&lib.name)?);
                let dest = paths.libraries_dir.join(&rel_path);
                if seen_cp.insert(dest.clone()) {
                    classpath.push(dest.clone());
                }
                tasks.push(DownloadTask {
                    url: artifact.url.clone(),
                    destination: dest.clone(),
                    checksum: Some(Checksum::Sha1(artifact.sha1.clone())),
                    expected_size: Some(artifact.size),
                    label: lib.name.clone(),
                });

                if lib.name.contains(":natives-") {
                    native_jobs.push(NativeArchiveJob {
                        jar_path: dest,
                        exclude: exclude.clone(),
                    });
                }
            }

            if let (Some(natives_map), Some(classifiers)) = (&lib.natives, &downloads.classifiers) {
                if let Some(template) = natives_map.get(&ctx.os_name) {
                    let classifier = resolve_native_classifier(template);
                    if let Some(native_art) = classifiers.get(&classifier) {
                        let rel_path = native_art
                            .path
                            .as_deref()
                            .map(PathBuf::from)
                            .unwrap_or_else(|| {
                                let base = maven_to_path(&lib.name).unwrap_or_default();
                                let stem = base
                                    .file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("native");
                                base.with_file_name(format!("{stem}-{classifier}.jar"))
                            });
                        let dest = paths.libraries_dir.join(rel_path);
                        tasks.push(DownloadTask {
                            url: native_art.url.clone(),
                            destination: dest.clone(),
                            checksum: Some(Checksum::Sha1(native_art.sha1.clone())),
                            expected_size: Some(native_art.size),
                            label: format!("{}:{classifier}", lib.name),
                        });
                        native_jobs.push(NativeArchiveJob {
                            jar_path: dest,
                            exclude,
                        });
                    }
                }
            }
        } else {
            let rel_path = maven_to_path(&lib.name)?;
            let dest = paths.libraries_dir.join(&rel_path);
            let base_url = lib.url.as_deref().unwrap_or(LIBRARIES_BASE_URL);
            let url = format!(
                "{}/{}",
                base_url.trim_end_matches('/'),
                rel_path.to_string_lossy().replace('\\', "/")
            );
            if seen_cp.insert(dest.clone()) {
                classpath.push(dest.clone());
            }
            tasks.push(DownloadTask {
                url,
                destination: dest,
                checksum: None,
                expected_size: None,
                label: lib.name.clone(),
            });
        }
    }

    classpath.push(client_jar.clone());

    downloader
        .download_batch(
            &format!("Preparing Minecraft {}", metadata.id),
            tasks,
            concurrency,
            cancel,
            progress_tx,
        )
        .await?;

    // Extract native shared libraries (.so / .dll / .dylib)
    let natives_dir_clone = natives_dir.clone();
    tokio::task::spawn_blocking(move || extract_natives(&natives_dir_clone, &native_jobs))
        .await??;

    Ok(PreparedMinecraft {
        version_id: metadata.id.clone(),
        client_jar,
        classpath,
        natives_dir,
        assets_dir: paths.assets_dir.clone(),
        asset_index_id: metadata.asset_index.id.clone(),
        logging_config,
        required_java_major: metadata
            .java_version
            .as_ref()
            .map(|j| j.major_version)
            .unwrap_or(8),
    })
}

fn extract_natives(natives_dir: &Path, jobs: &[NativeArchiveJob]) -> Result<()> {
    if natives_dir.exists() {
        std::fs::remove_dir_all(natives_dir)?;
    }
    std::fs::create_dir_all(natives_dir)?;

    for job in jobs {
        if !job.jar_path.is_file() {
            continue;
        }
        let file = std::fs::File::open(&job.jar_path)?;
        let mut archive = zip::ZipArchive::new(file)?;

        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            let Some(enclosed) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                continue;
            };
            let rel_str = enclosed.to_string_lossy();
            if entry.is_dir()
                || job
                    .exclude
                    .iter()
                    .any(|prefix| rel_str.starts_with(prefix.as_str()))
            {
                continue;
            }
            if !is_native_library_file(&enclosed) {
                continue;
            }

            let out_path = natives_dir.join(&enclosed);
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf)?;
            std::fs::write(out_path, buf)?;
        }
    }

    Ok(())
}

fn is_native_library_file(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(ext.as_str(), "so" | "dll" | "dylib" | "jnilib")
        || path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.contains(".so."))
}
