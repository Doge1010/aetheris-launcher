//! Modpack version management: listing every published version of the modpack an
//! instance belongs to, detecting newer releases, and switching an existing instance
//! to another version (upgrade or downgrade) in place.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tokio::fs;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::{
    detect_modpack_kind, extract_overrides_collect, manifest_from_link, rel_to_manifest_path,
    resolve_cf_loader, resolve_mrpack_loader, sanitize_relative_path, write_modpack_files_manifest,
    ModpackFilesManifest, ModpackInstallResult, ModpackKind, MODPACK_FILES_MANIFEST,
};
use crate::database::Database;
use crate::downloads::{Checksum, DownloadManager, DownloadProgress, DownloadTask};
use crate::error::{LauncherError, Result};
use crate::filesystem::AppPaths;
use crate::instances::{get_instance, set_instance_modpack, InstanceSummary, ModpackLink};
use crate::mods::ModSource;
use crate::settings::ModLoader;

const MODRINTH_API: &str = "https://api.modrinth.com/v2";
const CURSEFORGE_API: &str = "https://api.curseforge.com/v1";

/// Top-level folders inside a game directory that hold personal player data and are
/// never removed when a modpack version drops a previously managed path.
const PROTECTED_TOP_LEVEL: &[&str] = &[
    "saves",
    "screenshots",
    "logs",
    "crash-reports",
    "resourcepacks",
    "shaderpacks",
];

/// One published version of a modpack on its source (Modrinth or CurseForge).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModpackVersion {
    pub version_id: String,
    pub version_number: String,
    pub name: String,
    #[serde(default)]
    pub version_type: Option<String>,
    #[serde(default)]
    pub published: Option<String>,
    #[serde(default)]
    pub game_versions: Vec<String>,
    #[serde(default)]
    pub loaders: Vec<String>,
    #[serde(default)]
    pub download_url: Option<String>,
    pub filename: String,
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub changelog: Option<String>,
    #[serde(default)]
    pub external_download_required: bool,
}

impl ModpackVersion {
    /// Whether the archive can be downloaded automatically by the launcher.
    pub fn is_downloadable(&self) -> bool {
        self.download_url.is_some() && !self.external_download_required
    }
}

/// Result of checking an instance's modpack source for newer versions.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModpackUpdateStatus {
    /// `false` when the instance was not installed from a tracked modpack.
    pub linked: bool,
    pub source: Option<ModSource>,
    pub project_id: Option<String>,
    pub project_slug: Option<String>,
    pub project_title: Option<String>,
    pub project_url: Option<String>,
    pub current_version_id: Option<String>,
    pub current_version_number: Option<String>,
    /// Whether the installed version id still appears in the project's version list.
    pub current_version_found: bool,
    pub latest_version_id: Option<String>,
    pub latest_version_number: Option<String>,
    pub update_available: bool,
    /// Every published version, newest first (as reported by the source).
    pub versions: Vec<ModpackVersion>,
}

// --- Modrinth API shapes ---

#[derive(Debug, Deserialize)]
struct MrPackVersion {
    id: String,
    name: String,
    version_number: String,
    #[serde(default)]
    version_type: Option<String>,
    #[serde(default)]
    date_published: Option<String>,
    #[serde(default)]
    changelog: Option<String>,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    loaders: Vec<String>,
    #[serde(default)]
    files: Vec<MrPackVersionFile>,
}

#[derive(Debug, Deserialize)]
struct MrPackVersionFile {
    url: String,
    filename: String,
    #[serde(default)]
    primary: bool,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    hashes: MrPackHashes,
}

#[derive(Debug, Default, Deserialize)]
struct MrPackHashes {
    #[serde(default)]
    sha1: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MrProjectInfo {
    title: String,
    slug: String,
}

// --- CurseForge API shapes ---

#[derive(Debug, Deserialize)]
struct CfFilesPage {
    data: Vec<CfPackFile>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfPackFile {
    id: u64,
    display_name: String,
    file_name: String,
    #[serde(default)]
    release_type: Option<u8>,
    #[serde(default)]
    file_date: Option<String>,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    download_url: Option<String>,
    #[serde(default)]
    file_length: u64,
    #[serde(default)]
    hashes: Vec<CfPackHash>,
}

#[derive(Debug, Deserialize)]
struct CfPackHash {
    value: String,
    algo: u8,
}

#[derive(Debug, Deserialize)]
struct CfModInfoResponse {
    data: CfModInfo,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfModInfo {
    name: String,
    slug: String,
    #[serde(default)]
    links: Option<CfModLinks>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfModLinks {
    #[serde(default)]
    website_url: Option<String>,
}

fn require_cf_key(curseforge_api_key: Option<&str>) -> Result<&str> {
    curseforge_api_key
        .filter(|k| !k.trim().is_empty())
        .ok_or_else(|| {
            LauncherError::Validation(
                "CurseForge API key required to query CurseForge modpack versions".to_string(),
            )
        })
}

/// Fetches every published version of a modpack project, newest first.
pub async fn fetch_modpack_versions(
    downloader: &DownloadManager,
    source: ModSource,
    project_id: &str,
    curseforge_api_key: Option<&str>,
) -> Result<Vec<ModpackVersion>> {
    let mut versions: Vec<ModpackVersion> = match source {
        ModSource::Modrinth => {
            let raw: Vec<MrPackVersion> = downloader
                .client()
                .get(format!("{MODRINTH_API}/project/{project_id}/version"))
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            raw.into_iter().map(map_mr_pack_version).collect()
        }
        ModSource::CurseForge => {
            let api_key = require_cf_key(curseforge_api_key)?;
            let resp: CfFilesPage = downloader
                .client()
                .get(format!("{CURSEFORGE_API}/mods/{project_id}/files"))
                .header("x-api-key", api_key)
                .query(&[("pageSize", "50".to_string())])
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            resp.data.into_iter().map(map_cf_pack_file).collect()
        }
    };
    sort_newest_first(&mut versions);
    Ok(versions)
}

fn sort_newest_first(versions: &mut [ModpackVersion]) {
    // ISO-8601 timestamps sort lexicographically; entries without a date sink to the end.
    versions.sort_by(|a, b| b.published.cmp(&a.published));
}

fn map_mr_pack_version(v: MrPackVersion) -> ModpackVersion {
    let primary = v
        .files
        .iter()
        .find(|f| f.primary)
        .or_else(|| v.files.first());
    let (download_url, filename, sha1, size) = match primary {
        Some(f) => (
            Some(f.url.clone()),
            f.filename.clone(),
            f.hashes.sha1.clone(),
            f.size,
        ),
        None => (None, String::new(), None, 0),
    };
    ModpackVersion {
        version_id: v.id,
        version_number: v.version_number,
        name: v.name,
        version_type: v.version_type.map(|t| t.to_ascii_lowercase()),
        published: v.date_published,
        game_versions: v.game_versions,
        loaders: v.loaders,
        download_url,
        filename,
        sha1,
        size,
        changelog: v.changelog.filter(|c| !c.trim().is_empty()),
        external_download_required: false,
    }
}

fn map_cf_pack_file(f: CfPackFile) -> ModpackVersion {
    let sha1 = f
        .hashes
        .iter()
        .find(|h| h.algo == 1)
        .map(|h| h.value.clone());
    let version_type = f.release_type.map(|t| {
        match t {
            1 => "release",
            2 => "beta",
            3 => "alpha",
            _ => "other",
        }
        .to_string()
    });
    let mut loaders = Vec::new();
    let mut mc_versions = Vec::new();
    for gv in f.game_versions {
        let lower = gv.to_ascii_lowercase();
        if matches!(lower.as_str(), "fabric" | "forge" | "neoforge" | "quilt") {
            loaders.push(lower);
        } else {
            mc_versions.push(gv);
        }
    }
    let external_download_required = f.download_url.is_none();
    ModpackVersion {
        version_id: f.id.to_string(),
        version_number: f.display_name.clone(),
        name: f.display_name,
        version_type,
        published: f.file_date,
        game_versions: mc_versions,
        loaders,
        download_url: f.download_url,
        filename: f.file_name,
        sha1,
        size: f.file_length,
        changelog: None,
        external_download_required,
    }
}

/// Best-effort project title/slug/URL lookup; failures never block an update check.
async fn fetch_project_info(
    downloader: &DownloadManager,
    source: ModSource,
    project_id: &str,
    curseforge_api_key: Option<&str>,
) -> (Option<String>, Option<String>, Option<String>) {
    match source {
        ModSource::Modrinth => {
            let Ok(resp) = downloader
                .client()
                .get(format!("{MODRINTH_API}/project/{project_id}"))
                .send()
                .await
            else {
                return (None, None, None);
            };
            if !resp.status().is_success() {
                return (None, None, None);
            }
            match resp.json::<MrProjectInfo>().await {
                Ok(p) => {
                    let url = format!("https://modrinth.com/modpack/{}", p.slug);
                    (Some(p.title), Some(p.slug), Some(url))
                }
                Err(_) => (None, None, None),
            }
        }
        ModSource::CurseForge => {
            let Some(api_key) = curseforge_api_key.filter(|k| !k.trim().is_empty()) else {
                return (None, None, None);
            };
            let Ok(resp) = downloader
                .client()
                .get(format!("{CURSEFORGE_API}/mods/{project_id}"))
                .header("x-api-key", api_key)
                .send()
                .await
            else {
                return (None, None, None);
            };
            if !resp.status().is_success() {
                return (None, None, None);
            }
            match resp.json::<CfModInfoResponse>().await {
                Ok(body) => {
                    let info = body.data;
                    let url = info.links.and_then(|l| l.website_url).unwrap_or_else(|| {
                        format!(
                            "https://www.curseforge.com/minecraft/modpacks/{}",
                            info.slug
                        )
                    });
                    (Some(info.name), Some(info.slug), Some(url))
                }
                Err(_) => (None, None, None),
            }
        }
    }
}

/// Computes the installed version's position relative to every published version and
/// reports whether a newer automatically installable release exists.
pub fn build_update_status(
    instance: &InstanceSummary,
    source: ModSource,
    project_id: &str,
    project_info: (Option<String>, Option<String>, Option<String>),
    versions: Vec<ModpackVersion>,
) -> ModpackUpdateStatus {
    let (project_title, project_slug, project_url) = project_info;
    let current_id = instance.modpack_version_id.clone();
    let current_idx = current_id
        .as_ref()
        .and_then(|cid| versions.iter().position(|v| &v.version_id == cid));

    let mut update_available = false;
    let mut latest_version_id = None;
    let mut latest_version_number = None;
    if let Some(idx) = current_idx {
        let newer = &versions[..idx];
        if !newer.is_empty() {
            // Prefer the newest stable release among newer versions; fall back to the
            // newest newer version when only pre-releases exist.
            let is_release = |v: &ModpackVersion| v.version_type.as_deref() == Some("release");
            let pick = newer
                .iter()
                .find(|v| is_release(v) && v.is_downloadable())
                .or_else(|| newer.iter().find(|v| v.is_downloadable()));
            if let Some(p) = pick {
                update_available = true;
                latest_version_id = Some(p.version_id.clone());
                latest_version_number = Some(p.version_number.clone());
            }
        }
    }

    let current_version_number = instance
        .modpack_version_number
        .clone()
        .or_else(|| current_idx.map(|i| versions[i].version_number.clone()));

    ModpackUpdateStatus {
        linked: true,
        source: Some(source),
        project_id: Some(project_id.to_string()),
        project_slug,
        project_title,
        project_url,
        current_version_id: current_id,
        current_version_number: current_version_number.clone(),
        current_version_found: current_idx.is_some(),
        latest_version_id,
        latest_version_number,
        update_available,
        versions,
    }
}

/// Checks the modpack source of an instance for newer (or missing) releases.
/// Returns `linked: false` for instances that were not installed from a tracked modpack.
pub async fn check_modpack_updates(
    downloader: &DownloadManager,
    instance: &InstanceSummary,
    curseforge_api_key: Option<&str>,
) -> Result<ModpackUpdateStatus> {
    let (Some(source), Some(project_id)) = (
        instance.modpack_source,
        instance
            .modpack_project_id
            .clone()
            .filter(|p| !p.trim().is_empty()),
    ) else {
        return Ok(ModpackUpdateStatus {
            linked: false,
            source: None,
            project_id: None,
            project_slug: None,
            project_title: None,
            project_url: None,
            current_version_id: instance.modpack_version_id.clone(),
            current_version_number: instance.modpack_version_number.clone(),
            current_version_found: false,
            latest_version_id: None,
            latest_version_number: None,
            update_available: false,
            versions: Vec::new(),
        });
    };

    let versions =
        fetch_modpack_versions(downloader, source, &project_id, curseforge_api_key).await?;
    let info = fetch_project_info(downloader, source, &project_id, curseforge_api_key).await;
    Ok(build_update_status(
        instance,
        source,
        &project_id,
        info,
        versions,
    ))
}

async fn read_managed_manifest(root_dir: &Path) -> ModpackFilesManifest {
    let path = root_dir.join(MODPACK_FILES_MANIFEST);
    match fs::read(&path).await {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(_) => ModpackFilesManifest::default(),
    }
}

/// Deletes files that belonged to the previously installed modpack version but are
/// not part of the new one. Only paths inside the game directory are touched, and
/// personal top-level folders (saves, screenshots, resource/shader packs, logs) are
/// always preserved.
pub(super) fn remove_stale_managed_files(game_dir: &Path, stale: &[String]) -> Result<usize> {
    let mut removed = 0;
    for raw in stale {
        let Ok(rel) = sanitize_relative_path(raw) else {
            continue;
        };
        if let Some(first) = rel.components().next() {
            if let std::path::Component::Normal(seg) = first {
                let top = seg.to_string_lossy().to_ascii_lowercase();
                if PROTECTED_TOP_LEVEL.contains(&top.as_str()) {
                    continue;
                }
            } else {
                continue;
            }
        }
        let path = game_dir.join(&rel);
        if path.is_file() {
            if let Err(err) = std::fs::remove_file(&path) {
                tracing::warn!(path = %path.display(), error = %err, "Could not remove stale modpack file");
                continue;
            }
            removed += 1;
            // Prune now-empty parent folders up to (but excluding) the game directory.
            let mut parent = path.parent();
            while let Some(dir) = parent {
                if dir == game_dir || !dir.starts_with(game_dir) {
                    break;
                }
                if std::fs::remove_dir(dir).is_err() {
                    break;
                }
                parent = dir.parent();
            }
        }
    }
    Ok(removed)
}

/// Describes how to apply a modpack archive onto an existing game directory.
struct SwitchPlan {
    mc_version: String,
    mod_loader: ModLoader,
    loader_version: Option<String>,
    tasks: Vec<DownloadTask>,
    managed_files: Vec<String>,
    override_prefixes: Vec<String>,
    external_manual_files: Vec<String>,
}

async fn build_switch_plan(
    downloader: &DownloadManager,
    archive_path: &Path,
    game_dir: &Path,
    curseforge_api_key: Option<&str>,
) -> Result<SwitchPlan> {
    let archive_clone = archive_path.to_path_buf();
    let kind = tokio::task::spawn_blocking(move || detect_modpack_kind(&archive_clone)).await??;

    match kind {
        ModpackKind::Modrinth(index) => {
            let mc_version = index
                .dependencies
                .get("minecraft")
                .cloned()
                .ok_or_else(|| {
                    LauncherError::Validation(
                        "modrinth.index.json is missing dependencies.minecraft".into(),
                    )
                })?;
            let (mod_loader, loader_version) = resolve_mrpack_loader(&index.dependencies);
            let mut tasks = Vec::new();
            let mut managed_files = Vec::new();
            for entry in &index.files {
                if entry.env.as_ref().and_then(|e| e.client.as_deref()) == Some("unsupported") {
                    continue;
                }
                let Some(url) = entry.downloads.first() else {
                    continue;
                };
                let rel = sanitize_relative_path(&entry.path)?;
                managed_files.push(rel_to_manifest_path(&rel));
                tasks.push(DownloadTask {
                    url: url.clone(),
                    destination: game_dir.join(rel),
                    checksum: entry
                        .hashes
                        .sha1
                        .as_ref()
                        .map(|h| Checksum::Sha1(h.clone())),
                    expected_size: (entry.file_size > 0).then_some(entry.file_size),
                    label: entry.path.clone(),
                });
            }
            Ok(SwitchPlan {
                mc_version,
                mod_loader,
                loader_version,
                tasks,
                managed_files,
                override_prefixes: vec!["overrides/".to_string(), "client-overrides/".to_string()],
                external_manual_files: Vec::new(),
            })
        }
        ModpackKind::CurseForge(manifest) => {
            let (mod_loader, loader_version) = resolve_cf_loader(&manifest.minecraft.mod_loaders);
            let mut tasks = Vec::new();
            let mut managed_files = Vec::new();
            let mut external_manual_files = Vec::new();

            if !manifest.files.is_empty() {
                let api_key = require_cf_key(curseforge_api_key)?;
                #[derive(Serialize)]
                #[serde(rename_all = "camelCase")]
                struct BatchFilesReq {
                    file_ids: Vec<u64>,
                }
                #[derive(Deserialize)]
                struct BatchFilesResp {
                    data: Vec<CfBatchFile>,
                }
                #[derive(Deserialize)]
                #[serde(rename_all = "camelCase")]
                struct CfBatchFile {
                    id: u64,
                    mod_id: u64,
                    file_name: String,
                    file_length: u64,
                    download_url: Option<String>,
                }
                let file_ids: Vec<u64> = manifest.files.iter().map(|f| f.file_id).collect();
                let resp: BatchFilesResp = downloader
                    .client()
                    .post(format!("{CURSEFORGE_API}/mods/files"))
                    .header("x-api-key", api_key)
                    .json(&BatchFilesReq { file_ids })
                    .send()
                    .await?
                    .error_for_status()?
                    .json()
                    .await?;
                for f in resp.data {
                    let safe_name = Path::new(&f.file_name)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("mod.jar")
                        .to_string();
                    if let Some(url) = f.download_url {
                        managed_files.push(format!("mods/{safe_name}"));
                        tasks.push(DownloadTask {
                            url,
                            destination: game_dir.join("mods").join(&safe_name),
                            checksum: None,
                            expected_size: (f.file_length > 0).then_some(f.file_length),
                            label: safe_name,
                        });
                    } else {
                        external_manual_files.push(format!(
                            "{} (CurseForge project {}, file {})",
                            f.file_name, f.mod_id, f.id
                        ));
                    }
                }
            }

            let overrides_dir = manifest.overrides.trim().trim_matches('/');
            let overrides_dir = if overrides_dir.is_empty() {
                "overrides"
            } else {
                overrides_dir
            };
            Ok(SwitchPlan {
                mc_version: manifest.minecraft.version.clone(),
                mod_loader,
                loader_version,
                tasks,
                managed_files,
                override_prefixes: vec![format!("{overrides_dir}/")],
                external_manual_files,
            })
        }
    }
}

/// Downloads another version of the instance's modpack and applies it in place
/// (upgrade or downgrade).
///
/// Pack-managed files and overrides are replaced with the target version's; files
/// that were managed by the previous version and are no longer part of the pack are
/// removed, while personal files (saves, screenshots, logs, resource/shader packs),
/// extra mods added by the user, and instance settings are kept.
#[allow(clippy::too_many_arguments)]
pub async fn switch_modpack_version(
    db: &Database,
    paths: &AppPaths,
    downloader: &DownloadManager,
    instance_id: &str,
    target_version_id: &str,
    concurrency: usize,
    curseforge_api_key: Option<&str>,
    cancel: CancellationToken,
    progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
) -> Result<ModpackInstallResult> {
    let instance = get_instance(db, instance_id).await?;
    let (Some(source), Some(project_id)) = (
        instance.modpack_source,
        instance
            .modpack_project_id
            .clone()
            .filter(|p| !p.trim().is_empty()),
    ) else {
        return Err(LauncherError::Validation(
            "This instance is not linked to a modpack, so its modpack version cannot be changed."
                .to_string(),
        ));
    };

    let versions =
        fetch_modpack_versions(downloader, source, &project_id, curseforge_api_key).await?;
    let target = versions
        .iter()
        .find(|v| v.version_id == target_version_id)
        .cloned()
        .ok_or_else(|| LauncherError::NotFound(format!("Modpack version {target_version_id}")))?;
    if !target.is_downloadable() {
        return Err(LauncherError::Validation(format!(
            "Version {} of this modpack does not offer an automated download. Download it from the project page and install it as a new modpack instead.",
            target.version_number
        )));
    }
    let url = target
        .download_url
        .clone()
        .ok_or_else(|| LauncherError::Validation("Modpack version has no download URL".into()))?;
    if target.version_id == instance.modpack_version_id.as_deref().unwrap_or_default() {
        return Err(LauncherError::Validation(format!(
            "This instance is already on version {}.",
            target.version_number
        )));
    }

    let safe_name = Path::new(&target.filename)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("modpack.mrpack")
        .to_string();
    let staged = paths.cache_dir.join("modpacks").join(format!(
        "{}__{}__{}",
        instance.id, target.version_id, safe_name
    ));

    downloader
        .download_file(
            &DownloadTask {
                url,
                destination: staged.clone(),
                checksum: target.sha1.clone().map(Checksum::Sha1),
                expected_size: (target.size > 0).then_some(target.size),
                label: safe_name,
            },
            &cancel,
        )
        .await?;

    apply_switch_archive(
        db,
        paths,
        downloader,
        &instance,
        source,
        &project_id,
        &target.version_id,
        &target.version_number,
        &staged,
        concurrency,
        curseforge_api_key,
        cancel,
        progress_tx,
    )
    .await
}

/// Applies a staged modpack archive onto an existing instance's game directory and
/// records the new version (shared by the download flow and offline tests).
#[allow(clippy::too_many_arguments)]
async fn apply_switch_archive(
    db: &Database,
    paths: &AppPaths,
    downloader: &DownloadManager,
    instance: &InstanceSummary,
    source: ModSource,
    project_id: &str,
    target_version_id: &str,
    target_version_number: &str,
    staged: &Path,
    concurrency: usize,
    curseforge_api_key: Option<&str>,
    cancel: CancellationToken,
    progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
) -> Result<ModpackInstallResult> {
    let game_dir = PathBuf::from(&instance.game_dir);
    let root_dir = paths.instance_dir(&instance.id)?;
    let old_manifest = read_managed_manifest(&root_dir).await;
    let plan = build_switch_plan(downloader, staged, &game_dir, curseforge_api_key).await?;

    let downloaded_files = plan.tasks.len();
    downloader
        .download_batch(
            &format!("Switching {} to {}", instance.name, target_version_number),
            plan.tasks,
            concurrency,
            cancel,
            progress_tx,
        )
        .await?;

    let archive_clone = staged.to_path_buf();
    let game_clone = game_dir.clone();
    let prefixes = plan.override_prefixes.clone();
    let override_files = tokio::task::spawn_blocking(move || {
        let refs: Vec<&str> = prefixes.iter().map(String::as_str).collect();
        extract_overrides_collect(&archive_clone, &game_clone, &refs)
    })
    .await??;

    let new_managed: HashSet<String> = plan
        .managed_files
        .iter()
        .cloned()
        .chain(override_files.iter().cloned())
        .collect();
    let stale: Vec<String> = old_manifest
        .files
        .iter()
        .filter(|f| !new_managed.contains(*f))
        .cloned()
        .collect();
    let game_clone = game_dir.clone();
    tokio::task::spawn_blocking(move || remove_stale_managed_files(&game_clone, &stale)).await??;

    let link = ModpackLink {
        source,
        project_id: project_id.to_string(),
        version_id: Some(target_version_id.to_string()),
        version_number: Some(target_version_number.to_string()),
    };
    let updated = set_instance_modpack(
        db,
        paths,
        &instance.id,
        link.clone(),
        Some((plan.mc_version, plan.mod_loader, plan.loader_version)),
    )
    .await?;

    let mut manifest_files: Vec<String> = new_managed.into_iter().collect();
    manifest_files.sort();
    write_modpack_files_manifest(&root_dir, &manifest_from_link(Some(&link), manifest_files))
        .await?;

    Ok(ModpackInstallResult {
        instance: updated,
        downloaded_files,
        extracted_overrides: override_files.len(),
        external_manual_files: plan.external_manual_files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instances::create_instance;
    use crate::instances::CreateInstanceRequest;
    use crate::modpacks::{install_modpack_archive, ModrinthPackIndex, MrPackFile, MrPackHashes};
    use sha1::{Digest, Sha1};
    use std::collections::HashMap;
    use std::io::Write;
    use tempfile::tempdir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use zip::write::SimpleFileOptions;

    fn instance_on(version_id: Option<&str>) -> InstanceSummary {
        InstanceSummary {
            id: "pack-1234".into(),
            name: "Test Pack".into(),
            description: String::new(),
            icon: None,
            mc_version: "1.21.4".into(),
            mod_loader: ModLoader::Fabric,
            loader_version: Some("0.16.10".into()),
            game_dir: "/nonexistent/test/.minecraft".into(),
            java_path: None,
            min_memory_mb: None,
            max_memory_mb: None,
            jvm_args: None,
            custom_width: None,
            custom_height: None,
            last_played_at: None,
            total_playtime_secs: 0,
            modpack_source: Some(ModSource::Modrinth),
            modpack_project_id: Some("proj".into()),
            modpack_version_id: version_id.map(str::to_string),
            modpack_version_number: Some("1.0.0".into()),
        }
    }

    fn version(
        id: &str,
        kind: Option<&str>,
        published: Option<&str>,
        downloadable: bool,
    ) -> ModpackVersion {
        ModpackVersion {
            version_id: id.into(),
            version_number: id.into(),
            name: id.into(),
            version_type: kind.map(str::to_string),
            published: published.map(str::to_string),
            game_versions: vec!["1.21.4".into()],
            loaders: vec!["fabric".into()],
            download_url: downloadable.then(|| format!("https://example.invalid/{id}.mrpack")),
            filename: format!("{id}.mrpack"),
            sha1: None,
            size: 0,
            changelog: None,
            external_download_required: !downloadable,
        }
    }

    #[test]
    fn update_status_prefers_newest_release_over_newer_beta() {
        let versions = vec![
            version("2.1.0-beta", Some("beta"), Some("2026-03-01"), true),
            version("2.0.0", Some("release"), Some("2026-02-01"), true),
            version("1.5.0", Some("release"), Some("2026-01-01"), true),
            version("1.0.0", Some("release"), Some("2025-12-01"), true),
        ];
        let status = build_update_status(
            &instance_on(Some("1.0.0")),
            ModSource::Modrinth,
            "proj",
            (Some("Test Pack".into()), Some("test-pack".into()), None),
            versions,
        );
        assert!(status.linked);
        assert!(status.current_version_found);
        assert!(status.update_available);
        assert_eq!(status.latest_version_id.as_deref(), Some("2.0.0"));
        assert_eq!(status.latest_version_number.as_deref(), Some("2.0.0"));
        assert_eq!(status.project_slug.as_deref(), Some("test-pack"));
    }

    #[test]
    fn update_status_on_latest_version_reports_no_update() {
        let versions = vec![
            version("2.0.0", Some("release"), Some("2026-02-01"), true),
            version("1.0.0", Some("release"), Some("2025-12-01"), true),
        ];
        let status = build_update_status(
            &instance_on(Some("2.0.0")),
            ModSource::Modrinth,
            "proj",
            (None, None, None),
            versions,
        );
        assert!(status.current_version_found);
        assert!(!status.update_available);
        assert_eq!(status.latest_version_id, None);
    }

    #[test]
    fn update_status_handles_missing_installed_version() {
        let versions = vec![version("2.0.0", Some("release"), Some("2026-02-01"), true)];
        let status = build_update_status(
            &instance_on(Some("0.9.0")),
            ModSource::Modrinth,
            "proj",
            (None, None, None),
            versions,
        );
        assert!(!status.current_version_found);
        assert!(!status.update_available);
        assert_eq!(status.current_version_number.as_deref(), Some("1.0.0"));
    }

    #[test]
    fn update_status_skips_versions_without_automated_download() {
        let versions = vec![
            version("3.0.0", Some("release"), Some("2026-03-01"), false),
            version("2.5.0", Some("beta"), Some("2026-02-15"), true),
            version("1.0.0", Some("release"), Some("2025-12-01"), true),
        ];
        let status = build_update_status(
            &instance_on(Some("1.0.0")),
            ModSource::Modrinth,
            "proj",
            (None, None, None),
            versions,
        );
        assert!(status.update_available);
        assert_eq!(status.latest_version_id.as_deref(), Some("2.5.0"));

        // When the only newer version is external, no update is offered.
        let versions = vec![
            version("3.0.0", Some("release"), Some("2026-03-01"), false),
            version("1.0.0", Some("release"), Some("2025-12-01"), true),
        ];
        let status = build_update_status(
            &instance_on(Some("1.0.0")),
            ModSource::Modrinth,
            "proj",
            (None, None, None),
            versions,
        );
        assert!(!status.update_available);
        assert_eq!(status.latest_version_id, None);
    }

    #[tokio::test]
    async fn update_check_for_unlinked_instance_needs_no_network() {
        let downloader = DownloadManager::new("aetheris-test/0.1").unwrap();
        let mut instance = instance_on(None);
        instance.modpack_source = None;
        instance.modpack_project_id = None;
        let status = check_modpack_updates(&downloader, &instance, None)
            .await
            .unwrap();
        assert!(!status.linked);
        assert!(!status.update_available);
        assert!(status.versions.is_empty());
    }

    #[test]
    fn stale_cleanup_preserves_personal_files_and_prunes_empty_dirs() {
        let tmp = tempdir().unwrap();
        let game_dir = tmp.path().join("game");
        let write = |rel: &str, bytes: &[u8]| {
            let p = game_dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, bytes).unwrap();
        };
        write("mods/old.jar", b"old");
        write("mods/keep.jar", b"keep");
        write("config/nested/old.cfg", b"old");
        write("saves/world/level.dat", b"world");
        write("screenshots/shot.png", b"png");
        write("resourcepacks/personal.zip", b"zip");
        write("shaderpacks/personal.zip", b"zip");
        std::fs::write(tmp.path().join("outside.txt"), b"outside").unwrap();

        let stale: Vec<String> = vec![
            "mods/old.jar".into(),
            "config/nested/old.cfg".into(),
            "saves/world/level.dat".into(),
            "screenshots/shot.png".into(),
            "resourcepacks/personal.zip".into(),
            "shaderpacks/personal.zip".into(),
            "../outside.txt".into(),
        ];
        let removed = remove_stale_managed_files(&game_dir, &stale).unwrap();
        assert_eq!(removed, 2);
        assert!(!game_dir.join("mods/old.jar").exists());
        assert!(!game_dir.join("config/nested").exists());
        assert!(!game_dir.join("config").exists());
        assert!(game_dir.join("mods/keep.jar").is_file());
        assert!(game_dir.join("saves/world/level.dat").is_file());
        assert!(game_dir.join("screenshots/shot.png").is_file());
        assert!(game_dir.join("resourcepacks/personal.zip").is_file());
        assert!(game_dir.join("shaderpacks/personal.zip").is_file());
        assert!(tmp.path().join("outside.txt").is_file());
    }

    async fn spawn_static_server(files: HashMap<String, Vec<u8>>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let files = std::sync::Arc::new(files);
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let files = std::sync::Arc::clone(&files);
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");
                    let (status, body) = match files.get(path) {
                        Some(b) => ("200 OK", b.clone()),
                        None => ("404 Not Found", Vec::new()),
                    };
                    let head = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = socket.write_all(head.as_bytes()).await;
                    let _ = socket.write_all(&body).await;
                });
            }
        });
        format!("http://{addr}")
    }

    fn pack_file(path: &str, url: &str, bytes: &[u8]) -> MrPackFile {
        MrPackFile {
            path: path.to_string(),
            hashes: MrPackHashes {
                sha1: Some(hex::encode(Sha1::digest(bytes))),
                sha512: None,
            },
            env: None,
            downloads: vec![url.to_string()],
            file_size: bytes.len() as u64,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn write_mrpack(
        path: &Path,
        version_id: &str,
        mc_version: &str,
        loader_version: &str,
        files: Vec<MrPackFile>,
        overrides: &[(&str, &[u8])],
    ) {
        let f = std::fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(f);
        let opts = SimpleFileOptions::default();
        let index = ModrinthPackIndex {
            format_version: 1,
            game: "minecraft".into(),
            version_id: version_id.into(),
            name: "Switch Test Pack".into(),
            summary: Some("Pack for switch tests".into()),
            files,
            dependencies: HashMap::from([
                ("minecraft".into(), mc_version.into()),
                ("fabric-loader".into(), loader_version.into()),
            ]),
        };
        zip.start_file("modrinth.index.json", opts).unwrap();
        zip.write_all(&serde_json::to_vec(&index).unwrap()).unwrap();
        for (name, bytes) in overrides {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    #[tokio::test]
    async fn switches_modpack_version_in_place_and_keeps_user_data() {
        let tmp = tempdir().unwrap();
        let paths = AppPaths::from_root(tmp.path());
        paths.ensure_dirs().await.unwrap();
        let db = Database::open(&paths.db_path).await.unwrap();
        let downloader = DownloadManager::new("aetheris-test/0.1").unwrap();

        let a_v1 = b"mod-a-v1".to_vec();
        let b_v1 = b"mod-b-v1-bytes".to_vec();
        let a_v2 = b"mod-a-version-two".to_vec();
        let c_v2 = b"mod-c-v2".to_vec();
        let base = spawn_static_server(HashMap::from([
            ("/a-v1.jar".to_string(), a_v1.clone()),
            ("/b-v1.jar".to_string(), b_v1.clone()),
            ("/a-v2.jar".to_string(), a_v2.clone()),
            ("/c-v2.jar".to_string(), c_v2.clone()),
        ]))
        .await;

        let v1_path = tmp.path().join("pack-v1.mrpack");
        write_mrpack(
            &v1_path,
            "ver-1",
            "1.21.4",
            "0.16.10",
            vec![
                pack_file("mods/a.jar", &format!("{base}/a-v1.jar"), &a_v1),
                pack_file("mods/b.jar", &format!("{base}/b-v1.jar"), &b_v1),
            ],
            &[
                ("overrides/config/old.cfg", b"v1-old"),
                ("overrides/config/shared.cfg", b"v1"),
            ],
        );
        let v1_link = ModpackLink {
            source: ModSource::Modrinth,
            project_id: "proj".into(),
            version_id: Some("ver-1".into()),
            version_number: Some("1.0.0".into()),
        };
        let installed = install_modpack_archive(
            &db,
            &paths,
            &downloader,
            &v1_path,
            Some("Switch Test".into()),
            Some(v1_link),
            2,
            None,
            CancellationToken::new(),
            None,
        )
        .await
        .unwrap();
        assert_eq!(
            installed.instance.modpack_version_id.as_deref(),
            Some("ver-1")
        );

        let game_dir = PathBuf::from(&installed.instance.game_dir);
        // Personal data and a user-added mod that the pack does not manage.
        for (rel, bytes) in [
            ("saves/world/level.dat", b"world".as_slice()),
            ("screenshots/shot.png", b"png".as_slice()),
            ("resourcepacks/personal.zip", b"zip".as_slice()),
            ("shaderpacks/personal.zip", b"zip".as_slice()),
            ("logs/latest.log", b"log".as_slice()),
            ("mods/user-extra.jar", b"user".as_slice()),
        ] {
            let p = game_dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, bytes).unwrap();
        }

        // An untracked instance cannot be switched.
        let plain = create_instance(
            &db,
            &paths,
            CreateInstanceRequest {
                name: "Plain Instance".into(),
                description: String::new(),
                icon: None,
                mc_version: "1.21.4".into(),
                mod_loader: ModLoader::Fabric,
                loader_version: Some("0.16.10".into()),
                java_path: None,
                min_memory_mb: None,
                max_memory_mb: None,
                jvm_args: None,
                custom_width: None,
                custom_height: None,
            },
        )
        .await
        .unwrap();
        let err = switch_modpack_version(
            &db,
            &paths,
            &downloader,
            &plain.id,
            "ver-2",
            2,
            None,
            CancellationToken::new(),
            None,
        )
        .await
        .unwrap_err();
        assert!(matches!(err, LauncherError::Validation(_)));

        // Pack v2: drops b.jar and config/old.cfg, updates a.jar, adds c.jar and
        // changes the Minecraft and loader versions.
        let v2_path = tmp.path().join("pack-v2.mrpack");
        write_mrpack(
            &v2_path,
            "ver-2",
            "1.21.5",
            "0.16.11",
            vec![
                pack_file("mods/a.jar", &format!("{base}/a-v2.jar"), &a_v2),
                pack_file("mods/c.jar", &format!("{base}/c-v2.jar"), &c_v2),
            ],
            &[
                ("overrides/config/shared.cfg", b"v2"),
                ("overrides/config/new.cfg", b"new"),
            ],
        );

        let res = apply_switch_archive(
            &db,
            &paths,
            &downloader,
            &installed.instance,
            ModSource::Modrinth,
            "proj",
            "ver-2",
            "2.0.0",
            &v2_path,
            2,
            None,
            CancellationToken::new(),
            None,
        )
        .await
        .unwrap();

        assert_eq!(res.downloaded_files, 2);
        assert_eq!(res.extracted_overrides, 2);
        assert_eq!(res.instance.modpack_version_id.as_deref(), Some("ver-2"));
        assert_eq!(
            res.instance.modpack_version_number.as_deref(),
            Some("2.0.0")
        );
        assert_eq!(res.instance.mc_version, "1.21.5");
        assert_eq!(res.instance.loader_version.as_deref(), Some("0.16.11"));
        assert_eq!(res.instance.modpack_project_id.as_deref(), Some("proj"));

        let read = |rel: &str| std::fs::read(game_dir.join(rel)).unwrap_or_default();
        assert_eq!(read("mods/a.jar"), a_v2);
        assert_eq!(read("mods/c.jar"), c_v2);
        assert!(!game_dir.join("mods/b.jar").exists());
        assert!(!game_dir.join("config/old.cfg").exists());
        assert_eq!(read("config/shared.cfg"), b"v2");
        assert_eq!(read("config/new.cfg"), b"new");
        assert_eq!(read("mods/user-extra.jar"), b"user");
        assert_eq!(read("saves/world/level.dat"), b"world");
        assert_eq!(read("screenshots/shot.png"), b"png");
        assert_eq!(read("resourcepacks/personal.zip"), b"zip");
        assert_eq!(read("shaderpacks/personal.zip"), b"zip");
        assert_eq!(read("logs/latest.log"), b"log");

        let manifest =
            read_managed_manifest(&paths.instance_dir(&installed.instance.id).unwrap()).await;
        assert_eq!(manifest.version_id.as_deref(), Some("ver-2"));
        assert_eq!(manifest.project_id.as_deref(), Some("proj"));
        assert!(manifest.files.contains(&"mods/a.jar".to_string()));
        assert!(manifest.files.contains(&"mods/c.jar".to_string()));
        assert!(manifest.files.contains(&"config/new.cfg".to_string()));
        assert!(!manifest.files.contains(&"mods/b.jar".to_string()));
        assert!(!manifest.files.contains(&"config/old.cfg".to_string()));

        // The database row reflects the switch as well.
        let reloaded = crate::instances::get_instance(&db, &installed.instance.id)
            .await
            .unwrap();
        assert_eq!(reloaded.modpack_version_id.as_deref(), Some("ver-2"));

        // Downgrading back to v1 restores its files and drops v2-only files.
        let res = apply_switch_archive(
            &db,
            &paths,
            &downloader,
            &reloaded,
            ModSource::Modrinth,
            "proj",
            "ver-1",
            "1.0.0",
            &v1_path,
            2,
            None,
            CancellationToken::new(),
            None,
        )
        .await
        .unwrap();
        assert_eq!(res.instance.modpack_version_id.as_deref(), Some("ver-1"));
        assert_eq!(res.instance.mc_version, "1.21.4");
        assert_eq!(read("mods/a.jar"), a_v1);
        assert_eq!(read("mods/b.jar"), b_v1);
        assert!(!game_dir.join("mods/c.jar").exists());
        assert!(!game_dir.join("config/new.cfg").exists());
        assert!(game_dir.join("mods/user-extra.jar").is_file());
        assert!(game_dir.join("saves/world/level.dat").is_file());
    }
}
