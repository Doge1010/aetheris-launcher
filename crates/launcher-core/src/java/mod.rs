use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use tar::Archive;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

use crate::downloads::{Checksum, DownloadManager, DownloadTask};
use crate::error::{LauncherError, Result};

/// Metadata describing a discovered or launcher-managed Java runtime.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JavaInstallation {
    pub path: String,
    pub major_version: u32,
    pub version_string: String,
    pub vendor: String,
    pub arch: String,
    pub is_managed: bool,
}

#[derive(Debug, Deserialize)]
struct AdoptiumAsset {
    binary: AdoptiumBinary,
}

#[derive(Debug, Deserialize)]
struct AdoptiumBinary {
    package: AdoptiumPackage,
}

#[derive(Debug, Deserialize)]
struct AdoptiumPackage {
    name: String,
    link: String,
    checksum: String,
    size: u64,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: Option<String>,
    browser_download_url: String,
}

/// A resolved Temurin JRE archive ready to download.
#[derive(Debug, Clone, PartialEq, Eq)]
struct JavaDownload {
    name: String,
    url: String,
    sha256: String,
    size: Option<u64>,
}

/// Scans standard OS locations, `JAVA_HOME`, `PATH`, and managed runtimes for Java binaries.
pub async fn detect_java_installations(managed_java_dir: &Path) -> Vec<JavaInstallation> {
    let candidates = collect_candidate_binaries(managed_java_dir);
    let managed_prefix =
        std::fs::canonicalize(managed_java_dir).unwrap_or_else(|_| managed_java_dir.to_path_buf());

    let mut found = Vec::new();
    for bin in candidates {
        let is_managed = bin.starts_with(&managed_prefix) || bin.starts_with(managed_java_dir);
        if let Some(info) = probe_java_binary(&bin, is_managed).await {
            found.push(info);
        }
    }

    found.sort_by(|a, b| {
        b.major_version
            .cmp(&a.major_version)
            .then_with(|| b.is_managed.cmp(&a.is_managed))
            .then_with(|| a.path.cmp(&b.path))
    });
    found
}

/// Selects the best matching Java installation for a required Minecraft Java major version.
pub fn select_java_for_version<'a>(
    installations: &'a [JavaInstallation],
    required_major: u32,
    override_path: Option<&str>,
) -> Option<&'a JavaInstallation> {
    if let Some(explicit) = override_path.filter(|p| !p.trim().is_empty()) {
        if let Some(matched) = installations.iter().find(|j| j.path == explicit) {
            return Some(matched);
        }
    }

    // Prefer exact major version match (e.g. Java 8 for 1.8.9, Java 17 for 1.20.1, Java 21 for 1.21+)
    installations
        .iter()
        .find(|j| j.major_version == required_major)
}

/// Probes a single `java` executable path to extract version, vendor, and architecture.
pub async fn probe_java_binary(path: &Path, is_managed: bool) -> Option<JavaInstallation> {
    if !path.is_file() {
        return None;
    }

    let output = Command::new(path)
        .args(["-XshowSettings:properties", "-version"])
        .output()
        .await
        .ok()?;

    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let combined = format!("{stderr}\n{stdout}");

    parse_java_probe(&path.to_string_lossy(), &combined, is_managed)
}

/// Downloads and unpacks an Eclipse Temurin JRE matching `major_version` into `managed_java_dir`.
pub async fn install_java_runtime(
    downloader: &DownloadManager,
    managed_java_dir: &Path,
    major_version: u32,
    cancel: &CancellationToken,
) -> Result<JavaInstallation> {
    let os = adoptium_os();
    let arch = adoptium_arch();

    // The Adoptium API is the primary source, but it can be unreachable or answer
    // 403 (e.g. while it is temporarily offline), so fall back to the official
    // Temurin release assets published on GitHub.
    let resolved = match resolve_from_adoptium_api(downloader, major_version, os, arch).await {
        Ok(asset) => Ok(asset),
        Err(api_error) => {
            tracing::warn!(
                %api_error,
                "Adoptium API lookup failed; falling back to GitHub Temurin releases"
            );
            resolve_from_github_release(downloader, major_version, os, arch).await
        }
    };
    let asset = resolved?;

    let install_root = managed_java_dir.join(format!("temurin-{major_version}"));
    let archive_path = managed_java_dir.join(&asset.name);

    downloader
        .download_file(
            &DownloadTask {
                url: asset.url,
                destination: archive_path.clone(),
                checksum: Some(Checksum::Sha256(asset.sha256)),
                expected_size: asset.size,
                label: asset.name.clone(),
            },
            cancel,
        )
        .await?;

    if install_root.exists() {
        tokio::fs::remove_dir_all(&install_root).await?;
    }
    tokio::fs::create_dir_all(&install_root).await?;

    let archive_clone = archive_path.clone();
    let dest_clone = install_root.clone();
    tokio::task::spawn_blocking(move || extract_java_archive(&archive_clone, &dest_clone))
        .await??;
    let _ = tokio::fs::remove_file(&archive_path).await;

    let bin_name = java_executable_name();
    let binary = find_java_executable_in_dir(&install_root, bin_name).ok_or_else(|| {
        LauncherError::NotFound(format!("Extracted Java archive did not contain {bin_name}"))
    })?;

    probe_java_binary(&binary, true).await.ok_or_else(|| {
        LauncherError::Process(format!(
            "Downloaded Java runtime at {} failed version probe",
            binary.display()
        ))
    })
}

async fn resolve_from_adoptium_api(
    downloader: &DownloadManager,
    major_version: u32,
    os: &str,
    arch: &str,
) -> Result<JavaDownload> {
    let api_url = format!(
        "https://api.adoptium.net/v3/assets/latest/{major_version}/hotspot?architecture={arch}&image_type=jre&os={os}&vendor=eclipse"
    );

    let response = downloader.client().get(&api_url).send().await?;
    let status = response.status();
    if !status.is_success() {
        return Err(LauncherError::Validation(format!(
            "Adoptium API returned HTTP {status}"
        )));
    }

    let assets: Vec<AdoptiumAsset> = response.json().await?;
    let package = assets
        .into_iter()
        .next()
        .ok_or_else(|| {
            LauncherError::NotFound(format!(
                "No Adoptium Temurin JRE {major_version} available for {os}/{arch}"
            ))
        })?
        .binary
        .package;

    Ok(JavaDownload {
        name: package.name,
        url: package.link,
        sha256: package.checksum,
        size: Some(package.size),
    })
}

async fn resolve_from_github_release(
    downloader: &DownloadManager,
    major_version: u32,
    os: &str,
    arch: &str,
) -> Result<JavaDownload> {
    let release_url = format!(
        "https://api.github.com/repos/adoptium/temurin{major_version}-binaries/releases/latest"
    );

    let response = downloader
        .client()
        .get(&release_url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?;
    let status = response.status();
    if !status.is_success() {
        return Err(LauncherError::Validation(format!(
            "GitHub Temurin {major_version} release lookup failed with HTTP {status}"
        )));
    }
    let release: GithubRelease = response.json().await?;

    let asset = select_github_jre_asset(&release.assets, os, arch).ok_or_else(|| {
        LauncherError::NotFound(format!(
            "No Temurin JRE {major_version} archive found for {os}/{arch} (Adoptium API and GitHub fallback both failed)"
        ))
    })?;

    // Release assets carry a SHA-256 digest in newer API responses; older
    // releases publish a `<archive>.sha256.txt` sidecar file instead.
    let sha256 = match asset.digest.as_deref().and_then(parse_sha256_digest) {
        Some(digest) => digest,
        None => fetch_github_sha256_sidecar(downloader, asset).await?,
    };

    Ok(JavaDownload {
        name: asset.name.clone(),
        url: asset.browser_download_url.clone(),
        sha256,
        size: (asset.size > 0).then_some(asset.size),
    })
}

async fn fetch_github_sha256_sidecar(
    downloader: &DownloadManager,
    asset: &GithubAsset,
) -> Result<String> {
    let sidecar_url = format!("{}.sha256.txt", asset.browser_download_url);
    let response = downloader.client().get(&sidecar_url).send().await?;
    let status = response.status();
    if !status.is_success() {
        return Err(LauncherError::Validation(format!(
            "Checksum file for {} returned HTTP {status}",
            asset.name
        )));
    }
    let text = response.text().await?;
    parse_sha256_sidecar(&text).ok_or_else(|| {
        LauncherError::Validation(format!(
            "Could not read a SHA-256 checksum for {}",
            asset.name
        ))
    })
}

/// Extracts the hex digest from a GitHub asset `digest` field (`sha256:<hex>`).
fn parse_sha256_digest(digest: &str) -> Option<String> {
    let (algorithm, value) = digest.trim().split_once(':')?;
    if !algorithm.eq_ignore_ascii_case("sha256") {
        return None;
    }
    normalize_sha256_hex(value)
}

/// Extracts the hex digest from a `.sha256.txt` sidecar (`<hex>  <filename>`).
fn parse_sha256_sidecar(text: &str) -> Option<String> {
    let token = text.split_whitespace().next()?;
    normalize_sha256_hex(token)
}

fn normalize_sha256_hex(value: &str) -> Option<String> {
    let hex = value.trim();
    if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        Some(hex.to_ascii_lowercase())
    } else {
        None
    }
}

/// Picks the Temurin JRE archive for the host platform from a GitHub release.
fn select_github_jre_asset<'a>(
    assets: &'a [GithubAsset],
    os: &str,
    arch: &str,
) -> Option<&'a GithubAsset> {
    let expected_ext = if os == "windows" { ".zip" } else { ".tar.gz" };
    // Adoptium names archives `OpenJDK<M>U-jre_<arch>_<os>_hotspot_<version>.<ext>`;
    // macOS archives use the `mac` label, and Alpine builds add an `alpine-` prefix
    // (those do not match `_{os}_` so they are skipped).
    let marker = format!("-jre_{arch}_{os}_hotspot_");
    assets.iter().find(|asset| {
        let name = asset.name.as_str();
        name.contains(&marker)
            && name.ends_with(expected_ext)
            && !name.contains("alpine")
            && !name.contains("debugimage")
            && !name.contains("testimage")
    })
}

fn extract_java_archive(archive_path: &Path, dest_dir: &Path) -> Result<()> {
    let name = archive_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    if name.ends_with(".tar.gz") || name.ends_with(".tgz") {
        let file = std::fs::File::open(archive_path)?;
        let gz = GzDecoder::new(file);
        let mut archive = Archive::new(gz);
        archive.unpack(dest_dir)?;
        return Ok(());
    }

    if name.ends_with(".zip") {
        let file = std::fs::File::open(archive_path)?;
        let mut archive = zip::ZipArchive::new(file)?;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i)?;
            let Some(enclosed) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                continue;
            };
            let out_path = dest_dir.join(enclosed);
            if entry.is_dir() {
                std::fs::create_dir_all(&out_path)?;
            } else {
                if let Some(parent) = out_path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let mut out_file = std::fs::File::create(&out_path)?;
                let mut buf = Vec::new();
                entry.read_to_end(&mut buf)?;
                std::io::Write::write_all(&mut out_file, &buf)?;
            }
        }
        return Ok(());
    }

    Err(LauncherError::Validation(format!(
        "Unsupported Java archive format: {}",
        archive_path.display()
    )))
}

fn find_java_executable_in_dir(root: &Path, bin_name: &str) -> Option<PathBuf> {
    let direct = root.join("bin").join(bin_name);
    if direct.is_file() {
        return Some(direct);
    }

    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let sub = entry.path();
        if sub.is_dir() {
            let bin = sub.join("bin").join(bin_name);
            if bin.is_file() {
                return Some(bin);
            }
            let mac_bin = sub.join("Contents/Home/bin").join(bin_name);
            if mac_bin.is_file() {
                return Some(mac_bin);
            }
        }
    }
    None
}

fn collect_candidate_binaries(managed_java_dir: &Path) -> Vec<PathBuf> {
    let bin_name = java_executable_name();
    let mut seen = BTreeSet::new();

    let mut push_bin = |path: PathBuf| {
        if path.is_file() {
            let canonical = std::fs::canonicalize(&path).unwrap_or(path);
            seen.insert(canonical);
        }
    };

    if let Ok(entries) = std::fs::read_dir(managed_java_dir) {
        for entry in entries.flatten() {
            if let Some(found) = find_java_executable_in_dir(&entry.path(), bin_name) {
                push_bin(found);
            }
        }
    }

    if let Ok(java_home) = std::env::var("JAVA_HOME") {
        push_bin(PathBuf::from(java_home).join("bin").join(bin_name));
    }

    if let Ok(path_env) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_env) {
            push_bin(dir.join(bin_name));
        }
    }

    for jvm_root in platform_jvm_roots() {
        if let Ok(entries) = std::fs::read_dir(jvm_root) {
            for entry in entries.flatten() {
                let p = entry.path();
                push_bin(p.join("bin").join(bin_name));
                push_bin(p.join("Contents/Home/bin").join(bin_name));
            }
        }
    }

    seen.into_iter().collect()
}

fn platform_jvm_roots() -> Vec<PathBuf> {
    #[cfg(target_os = "linux")]
    {
        let mut roots = vec![
            PathBuf::from("/usr/lib/jvm"),
            PathBuf::from("/usr/lib64/jvm"),
            PathBuf::from("/opt/java"),
        ];
        if let Ok(home) = std::env::var("HOME") {
            roots.push(PathBuf::from(home).join(".sdkman/candidates/java"));
        }
        roots
    }
    #[cfg(target_os = "macos")]
    {
        let mut roots = vec![PathBuf::from("/Library/Java/JavaVirtualMachines")];
        if let Ok(home) = std::env::var("HOME") {
            roots.push(PathBuf::from(home).join("Library/Java/JavaVirtualMachines"));
        }
        roots
    }
    #[cfg(target_os = "windows")]
    {
        vec![
            PathBuf::from(r"C:\Program Files\Java"),
            PathBuf::from(r"C:\Program Files\Eclipse Adoptium"),
            PathBuf::from(r"C:\Program Files\Microsoft"),
            PathBuf::from(r"C:\Program Files\Zulu"),
        ]
    }
}

fn java_executable_name() -> &'static str {
    if cfg!(windows) {
        "java.exe"
    } else {
        "java"
    }
}

fn adoptium_os() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "mac"
    } else {
        "linux"
    }
}

fn adoptium_arch() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "aarch64",
        "x86" => "x86",
        other => other,
    }
}

/// Parses `java -XshowSettings:properties -version` output into a structured `JavaInstallation`.
pub fn parse_java_probe(path: &str, output: &str, is_managed: bool) -> Option<JavaInstallation> {
    let mut version_string = None;
    let mut vendor = None;
    let mut arch = None;

    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(val) = trimmed.strip_prefix("java.version = ") {
            version_string = Some(val.trim().to_string());
        } else if let Some(val) = trimmed.strip_prefix("java.vendor = ") {
            vendor = Some(val.trim().to_string());
        } else if let Some(val) = trimmed.strip_prefix("os.arch = ") {
            arch = Some(val.trim().to_string());
        }
    }

    if version_string.is_none() {
        for line in output.lines() {
            if let Some(start) = line.find("version \"") {
                let rest = &line[start + 9..];
                if let Some(end) = rest.find('"') {
                    version_string = Some(rest[..end].to_string());
                    break;
                }
            }
        }
    }

    let version_string = version_string?;
    let major_version = parse_java_major(&version_string)?;

    Some(JavaInstallation {
        path: path.to_string(),
        major_version,
        version_string,
        vendor: vendor.unwrap_or_else(|| "Unknown".to_string()),
        arch: arch.unwrap_or_else(|| std::env::consts::ARCH.to_string()),
        is_managed,
    })
}

/// Parses Java version strings (`1.8.0_412`, `17.0.10`, `21.0.5+11`) into major integer versions.
pub fn parse_java_major(version: &str) -> Option<u32> {
    let clean = version.split(['+', '-']).next()?.trim();
    let mut parts = clean.split('.');
    let first = parts.next()?.parse::<u32>().ok()?;
    if first == 1 {
        parts.next()?.parse::<u32>().ok()
    } else {
        Some(first)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_legacy_and_modern_java_versions() {
        assert_eq!(parse_java_major("1.8.0_412"), Some(8));
        assert_eq!(parse_java_major("17.0.12"), Some(17));
        assert_eq!(parse_java_major("21.0.5+11-LTS"), Some(21));
    }

    #[test]
    fn parses_xshowsettings_output() {
        let sample = r#"
Property settings:
    java.vendor = Eclipse Adoptium
    java.version = 21.0.5
    os.arch = amd64
openjdk version "21.0.5" 2024-10-15 LTS
"#;
        let info = parse_java_probe("/usr/lib/jvm/java-21/bin/java", sample, false).unwrap();
        assert_eq!(info.major_version, 21);
        assert_eq!(info.vendor, "Eclipse Adoptium");
        assert_eq!(info.arch, "amd64");
        assert!(!info.is_managed);
    }

    #[test]
    fn selects_exact_major_version_first() {
        let jvms = vec![
            JavaInstallation {
                path: "/jvm/21/bin/java".into(),
                major_version: 21,
                version_string: "21.0.5".into(),
                vendor: "Eclipse Adoptium".into(),
                arch: "amd64".into(),
                is_managed: false,
            },
            JavaInstallation {
                path: "/jvm/17/bin/java".into(),
                major_version: 17,
                version_string: "17.0.12".into(),
                vendor: "Eclipse Adoptium".into(),
                arch: "amd64".into(),
                is_managed: true,
            },
        ];

        let selected = select_java_for_version(&jvms, 17, None).unwrap();
        assert_eq!(selected.major_version, 17);
        assert!(select_java_for_version(&jvms, 8, None).is_none());
    }

    fn gh_asset(name: &str) -> GithubAsset {
        GithubAsset {
            name: name.to_string(),
            size: 10,
            digest: None,
            browser_download_url: format!("https://example.invalid/{name}"),
        }
    }

    #[test]
    fn selects_matching_temurin_jre_asset_from_github_release() {
        let assets = vec![
            gh_asset("OpenJDK25U-jdk_x64_linux_hotspot_25.0.5.1_2.tar.gz"),
            gh_asset("OpenJDK25U-jre_x64_alpine-linux_hotspot_25.0.5.1_2.tar.gz"),
            gh_asset("OpenJDK25U-jre_x64_linux_hotspot_25.0.5.1_2.tar.gz.json"),
            gh_asset("OpenJDK25U-jre_x64_linux_hotspot_25.0.5.1_2.tar.gz.sha256.txt"),
            gh_asset("OpenJDK25U-jre_x64_mac_hotspot_25.0.5.1_2.tar.gz"),
            gh_asset("OpenJDK25U-jre_x64_windows_hotspot_25.0.5.1_2.zip"),
            gh_asset("OpenJDK25U-jre_aarch64_linux_hotspot_25.0.5.1_2.tar.gz"),
            gh_asset("OpenJDK25U-jre_x64_linux_hotspot_25.0.5.1_2.tar.gz"),
        ];

        assert_eq!(
            select_github_jre_asset(&assets, "linux", "x64")
                .unwrap()
                .name,
            "OpenJDK25U-jre_x64_linux_hotspot_25.0.5.1_2.tar.gz"
        );
        assert_eq!(
            select_github_jre_asset(&assets, "windows", "x64")
                .unwrap()
                .name,
            "OpenJDK25U-jre_x64_windows_hotspot_25.0.5.1_2.zip"
        );
        assert_eq!(
            select_github_jre_asset(&assets, "mac", "x64").unwrap().name,
            "OpenJDK25U-jre_x64_mac_hotspot_25.0.5.1_2.tar.gz"
        );
        assert!(select_github_jre_asset(&assets, "linux", "aarch64").is_some());
        assert!(select_github_jre_asset(&assets, "windows", "x86").is_none());
    }

    #[test]
    fn parses_github_digest_and_sidecar_checksums() {
        let digest = "sha256:2EDEF9E4F81EC5EE426D023336D4CFBD7B4644E99884E7A73A6A867B70B17ACF";
        assert_eq!(
            parse_sha256_digest(digest).as_deref(),
            Some("2edef9e4f81ec5ee426d023336d4cfbd7b4644e99884e7a73a6a867b70b17acf")
        );
        assert_eq!(parse_sha256_digest("sha512:abcd"), None);
        assert_eq!(parse_sha256_digest("not-a-digest"), None);

        let sidecar = "2edef9e4f81ec5ee426d023336d4cfbd7b4644e99884e7a73a6a867b70b17acf  OpenJDK25U-jre_x64_linux_hotspot_25.0.5.1_2.tar.gz\n";
        assert_eq!(
            parse_sha256_sidecar(sidecar).as_deref(),
            Some("2edef9e4f81ec5ee426d023336d4cfbd7b4644e99884e7a73a6a867b70b17acf")
        );
        assert_eq!(parse_sha256_sidecar(""), None);
        assert_eq!(parse_sha256_sidecar("zzzz  file.tar.gz"), None);
    }
}
