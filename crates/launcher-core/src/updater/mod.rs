use serde::{Deserialize, Serialize};

use crate::downloads::DownloadManager;
use crate::error::Result;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub release_notes: String,
    pub published_at: String,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    published_at: String,
}

/// Checks a GitHub Releases endpoint for a newer launcher version.
pub async fn check_for_launcher_updates(
    downloader: &DownloadManager,
    repo_slug: &str,
) -> Result<UpdateCheckResult> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let url = format!("https://api.github.com/repos/{repo_slug}/releases/latest");
    let release: GithubRelease = downloader
        .client()
        .get(url)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let latest = release.tag_name.trim_start_matches('v').to_string();
    let update_available = is_newer_semver(&current, &latest);

    Ok(UpdateCheckResult {
        current_version: current,
        latest_version: latest,
        update_available,
        release_url: release.html_url,
        release_notes: release.body,
        published_at: release.published_at,
    })
}

pub fn is_newer_semver(current: &str, candidate: &str) -> bool {
    let parse = |s: &str| -> (u64, u64, u64) {
        let clean = s.split('-').next().unwrap_or(s);
        let mut parts = clean.split('.').filter_map(|p| p.parse::<u64>().ok());
        (
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
            parts.next().unwrap_or(0),
        )
    };
    parse(candidate) > parse(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_versions_accurately() {
        assert!(is_newer_semver("0.1.0", "0.2.0"));
        assert!(is_newer_semver("0.1.9", "0.1.10"));
        assert!(!is_newer_semver("1.0.0", "0.9.9"));
        assert!(!is_newer_semver("0.1.0", "0.1.0"));
    }
}
