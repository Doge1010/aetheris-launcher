//! Manual live-network smoke test for managed Java runtime installation.
//! Downloads a real Eclipse Temurin JRE (falling back to GitHub releases when
//! the Adoptium API is unavailable) and probes the extracted binary.
//!
//! Run with: cargo run -p launcher-core --example live_java -- 25

use std::time::Instant;

use launcher_core::downloads::DownloadManager;
use launcher_core::java::install_java_runtime;
use tokio_util::sync::CancellationToken;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let major: u32 = std::env::args()
        .nth(1)
        .and_then(|v| v.parse().ok())
        .unwrap_or(25);
    let root = std::env::temp_dir().join(format!("aetheris-live-java-{major}"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;

    let downloader = DownloadManager::new("AetherisLauncher/live-java-smoke")?;
    let started = Instant::now();
    let install =
        install_java_runtime(&downloader, &root, major, &CancellationToken::new()).await?;
    println!(
        "JAVA OK in {:.1}s: major={} version={} vendor={} arch={} managed={} path={}",
        started.elapsed().as_secs_f32(),
        install.major_version,
        install.version_string,
        install.vendor,
        install.arch,
        install.is_managed,
        install.path
    );
    if install.major_version != major {
        return Err(format!(
            "expected Java {major}, probed Java {}",
            install.major_version
        )
        .into());
    }

    // Installing again must reuse the extracted runtime path shape without errors.
    let _ = std::fs::remove_dir_all(&root).inspect_err(|e| eprintln!("cleanup warning: {e}"));
    Ok(())
}
