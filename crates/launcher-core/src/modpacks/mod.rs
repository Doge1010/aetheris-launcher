use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha1::{Digest as _, Sha1};
use sha2::Sha512;
use tokio::fs;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use zip::write::SimpleFileOptions;

use crate::database::Database;
use crate::downloads::{Checksum, DownloadManager, DownloadProgress, DownloadTask};
use crate::error::{LauncherError, Result};
use crate::filesystem::AppPaths;
use crate::instances::{
    create_instance, delete_instance, get_instance, set_instance_modpack, CreateInstanceRequest,
    InstanceSummary, ModpackLink,
};
use crate::mods::ModSource;
use crate::settings::ModLoader;

mod versions;
pub use versions::{
    check_modpack_updates, switch_modpack_version, ModpackUpdateStatus, ModpackVersion,
};

/// File name (inside the instance root, next to `instance.json`) that records which
/// files are owned by the installed modpack version so a later version switch can
/// remove stale pack files without touching personal files.
pub(crate) const MODPACK_FILES_MANIFEST: &str = "modpack-files.json";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ModpackFilesManifest {
    #[serde(default)]
    pub source: Option<ModSource>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub version_id: Option<String>,
    #[serde(default)]
    pub version_number: Option<String>,
    #[serde(default)]
    pub files: Vec<String>,
}

pub(crate) async fn write_modpack_files_manifest(
    root_dir: &Path,
    manifest: &ModpackFilesManifest,
) -> Result<()> {
    fs::create_dir_all(root_dir).await?;
    let bytes = serde_json::to_vec_pretty(manifest)?;
    fs::write(root_dir.join(MODPACK_FILES_MANIFEST), bytes).await?;
    Ok(())
}

pub(crate) fn manifest_from_link(
    link: Option<&ModpackLink>,
    files: Vec<String>,
) -> ModpackFilesManifest {
    ModpackFilesManifest {
        source: link.map(|l| l.source),
        project_id: link.map(|l| l.project_id.clone()),
        version_id: link.and_then(|l| l.version_id.clone()),
        version_number: link.and_then(|l| l.version_number.clone()),
        files,
    }
}

/// Best-effort lookup of a Modrinth modpack version's project so locally imported
/// `.mrpack` files exported by Modrinth can still be tracked for version updates.
async fn resolve_modrinth_pack_link(
    downloader: &DownloadManager,
    version_id: &str,
) -> Option<ModpackLink> {
    let vid = version_id.trim();
    if vid.is_empty() || vid.len() > 64 {
        return None;
    }
    #[derive(Deserialize)]
    struct MrVersionRef {
        id: String,
        project_id: String,
        version_number: String,
    }
    let resp = downloader
        .client()
        .get(format!("https://api.modrinth.com/v2/version/{vid}"))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: MrVersionRef = resp.json().await.ok()?;
    Some(ModpackLink {
        source: ModSource::Modrinth,
        project_id: v.project_id,
        version_id: Some(v.id),
        version_number: Some(v.version_number),
    })
}

/// Best-effort lookup of a modpack project's icon URL so a freshly installed
/// instance shows the pack logo. Returns `None` when the project or its icon
/// cannot be resolved (for example CurseForge without an API key).
pub(crate) async fn resolve_modpack_icon(
    downloader: &DownloadManager,
    link: Option<&ModpackLink>,
    curseforge_api_key: Option<&str>,
) -> Option<String> {
    let link = link?;
    match link.source {
        ModSource::Modrinth => {
            let project_id = link.project_id.trim();
            if project_id.is_empty() {
                return None;
            }
            #[derive(Deserialize)]
            struct MrProjectIcon {
                icon_url: Option<String>,
            }
            let resp = downloader
                .client()
                .get(format!("https://api.modrinth.com/v2/project/{project_id}"))
                .send()
                .await
                .ok()?;
            if !resp.status().is_success() {
                return None;
            }
            resp.json::<MrProjectIcon>().await.ok()?.icon_url
        }
        ModSource::CurseForge => {
            let api_key = curseforge_api_key.filter(|k| !k.trim().is_empty())?;
            let mod_id: u64 = link.project_id.trim().parse().ok()?;
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct CfLogoIcon {
                url: Option<String>,
                thumbnail_url: Option<String>,
            }
            #[derive(Deserialize)]
            struct CfModIcon {
                logo: Option<CfLogoIcon>,
            }
            #[derive(Deserialize)]
            struct CfModResponse {
                data: CfModIcon,
            }
            let resp = downloader
                .client()
                .get(format!("https://api.curseforge.com/v1/mods/{mod_id}"))
                .header("x-api-key", api_key)
                .send()
                .await
                .ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let body: CfModResponse = resp.json().await.ok()?;
            body.data.logo.and_then(|l| l.thumbnail_url.or(l.url))
        }
    }
}

/// `modrinth.index.json` schema inside a `.mrpack` archive.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModrinthPackIndex {
    #[serde(default = "default_format_version")]
    pub format_version: u32,
    #[serde(default = "default_game")]
    pub game: String,
    #[serde(default)]
    pub version_id: String,
    pub name: String,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub files: Vec<MrPackFile>,
    #[serde(default)]
    pub dependencies: HashMap<String, String>,
}

fn default_format_version() -> u32 {
    1
}

fn default_game() -> String {
    "minecraft".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MrPackFile {
    pub path: String,
    #[serde(default)]
    pub hashes: MrPackHashes,
    #[serde(default)]
    pub env: Option<MrPackEnv>,
    #[serde(default)]
    pub downloads: Vec<String>,
    #[serde(default)]
    pub file_size: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MrPackHashes {
    #[serde(default)]
    pub sha1: Option<String>,
    #[serde(default)]
    pub sha512: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MrPackEnv {
    #[serde(default)]
    pub client: Option<String>,
    #[serde(default)]
    pub server: Option<String>,
}

/// CurseForge `manifest.json` schema inside a CurseForge modpack zip.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurseForgePackManifest {
    pub minecraft: CfPackMinecraft,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub files: Vec<CfPackFileRef>,
    #[serde(default = "default_overrides")]
    pub overrides: String,
}

fn default_overrides() -> String {
    "overrides".to_string()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfPackMinecraft {
    pub version: String,
    #[serde(default)]
    pub mod_loaders: Vec<CfPackLoader>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CfPackLoader {
    pub id: String,
    #[serde(default)]
    pub primary: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CfPackFileRef {
    #[serde(rename = "projectID")]
    pub project_id: u64,
    #[serde(rename = "fileID")]
    pub file_id: u64,
    #[serde(default = "default_true")]
    pub required: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModpackInstallResult {
    pub instance: InstanceSummary,
    pub downloaded_files: usize,
    pub extracted_overrides: usize,
    pub external_manual_files: Vec<String>,
}

/// Emits a modpack-install progress phase to the UI (`total_files == 0` means an
/// indeterminate phase such as reading the archive or extracting overrides).
#[allow(clippy::too_many_arguments)]
fn emit_modpack_progress(
    progress_tx: &Option<mpsc::UnboundedSender<DownloadProgress>>,
    operation: &str,
    total_files: usize,
    completed_files: usize,
    downloaded_bytes: u64,
    total_bytes: u64,
    current_file: &str,
) {
    if let Some(tx) = progress_tx {
        let _ = tx.send(DownloadProgress {
            operation: operation.to_string(),
            total_files,
            completed_files,
            downloaded_bytes,
            total_bytes,
            current_file: current_file.to_string(),
        });
    }
}

/// Installs a local `.mrpack` or CurseForge modpack `.zip` into a new isolated instance.
#[allow(clippy::too_many_arguments)]
pub async fn install_modpack_archive(
    db: &Database,
    paths: &AppPaths,
    downloader: &DownloadManager,
    archive_path: &Path,
    override_name: Option<String>,
    meta: Option<ModpackLink>,
    concurrency: usize,
    curseforge_api_key: Option<&str>,
    cancel: CancellationToken,
    progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
) -> Result<ModpackInstallResult> {
    let archive_name = archive_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("modpack")
        .to_string();
    emit_modpack_progress(
        &progress_tx,
        "Reading modpack archive",
        0,
        0,
        0,
        0,
        &archive_name,
    );
    let archive_clone = archive_path.to_path_buf();
    let kind = tokio::task::spawn_blocking(move || detect_modpack_kind(&archive_clone)).await??;

    // Meta/icon lookups happen before the instance is created, so announce the
    // preparing phase up front to keep the loading bar alive.
    emit_modpack_progress(&progress_tx, "Preparing modpack", 0, 0, 0, 0, &archive_name);

    match kind {
        ModpackKind::Modrinth(index) => {
            install_mrpack(
                db,
                paths,
                downloader,
                archive_path,
                index,
                override_name,
                meta,
                concurrency,
                cancel,
                progress_tx,
            )
            .await
        }
        ModpackKind::CurseForge(manifest) => {
            install_curseforge_pack(
                db,
                paths,
                downloader,
                archive_path,
                manifest,
                override_name,
                meta,
                concurrency,
                curseforge_api_key,
                cancel,
                progress_tx,
            )
            .await
        }
    }
}

/// Downloads a remote modpack archive (`.mrpack` or `.zip`) and installs it.
#[allow(clippy::too_many_arguments)]
pub async fn install_modpack_from_url(
    db: &Database,
    paths: &AppPaths,
    downloader: &DownloadManager,
    url: &str,
    filename: &str,
    expected_sha1: Option<String>,
    override_name: Option<String>,
    meta: Option<ModpackLink>,
    concurrency: usize,
    curseforge_api_key: Option<&str>,
    cancel: CancellationToken,
    progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
) -> Result<ModpackInstallResult> {
    let safe_name = Path::new(filename)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("modpack.mrpack");
    let staged = paths.cache_dir.join("modpacks").join(safe_name);

    emit_modpack_progress(
        &progress_tx,
        "Downloading modpack archive",
        1,
        0,
        0,
        0,
        safe_name,
    );
    downloader
        .download_file(
            &DownloadTask {
                url: url.to_string(),
                destination: staged.clone(),
                checksum: expected_sha1.map(Checksum::Sha1),
                expected_size: None,
                label: safe_name.to_string(),
            },
            &cancel,
        )
        .await?;
    let archive_size = fs::metadata(&staged).await.map(|m| m.len()).unwrap_or(0);
    emit_modpack_progress(
        &progress_tx,
        "Downloading modpack archive",
        1,
        1,
        archive_size,
        archive_size,
        safe_name,
    );

    install_modpack_archive(
        db,
        paths,
        downloader,
        &staged,
        override_name,
        meta,
        concurrency,
        curseforge_api_key,
        cancel,
        progress_tx,
    )
    .await
}

/// Exports an existing instance as a Modrinth `.mrpack` archive (`modrinth.index.json` + `overrides/`).
pub async fn export_instance_as_mrpack(
    db: &Database,
    instance_id: &str,
    dest_mrpack: &Path,
) -> Result<()> {
    let instance = get_instance(db, instance_id).await?;
    let game_dir = PathBuf::from(&instance.game_dir);
    let dest_clone = dest_mrpack.to_path_buf();

    tokio::task::spawn_blocking(move || {
        let mut dependencies = HashMap::new();
        dependencies.insert("minecraft".to_string(), instance.mc_version.clone());
        if let Some(loader_ver) = &instance.loader_version {
            let dep_key = match instance.mod_loader {
                ModLoader::Fabric => Some("fabric-loader"),
                ModLoader::Quilt => Some("quilt-loader"),
                ModLoader::Forge => Some("forge"),
                ModLoader::NeoForge => Some("neoforge"),
                ModLoader::Vanilla => None,
            };
            if let Some(k) = dep_key {
                dependencies.insert(k.to_string(), loader_ver.clone());
            }
        }

        let index = ModrinthPackIndex {
            format_version: 1,
            game: "minecraft".to_string(),
            version_id: "1.0.0".to_string(),
            name: instance.name.clone(),
            summary: (!instance.description.is_empty()).then_some(instance.description.clone()),
            files: Vec::new(),
            dependencies,
        };

        let file = std::fs::File::create(&dest_clone)?;
        let mut zip = zip::ZipWriter::new(file);
        let opts =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        zip.start_file("modrinth.index.json", opts)?;
        zip.write_all(&serde_json::to_vec_pretty(&index)?)?;

        let mut stack = vec![game_dir.clone()];
        while let Some(dir) = stack.pop() {
            if !dir.is_dir() {
                continue;
            }
            for entry in std::fs::read_dir(&dir)? {
                let entry = entry?;
                let path = entry.path();
                let rel = path
                    .strip_prefix(&game_dir)
                    .map_err(|e| LauncherError::Validation(e.to_string()))?;
                let rel_str = rel.to_string_lossy().replace('\\', "/");

                if rel_str.starts_with("logs") || rel_str.starts_with("crash-reports") {
                    continue;
                }

                if path.is_dir() {
                    stack.push(path);
                } else {
                    zip.start_file(format!("overrides/{rel_str}"), opts)?;
                    let mut f = std::fs::File::open(&path)?;
                    let mut buf = Vec::new();
                    f.read_to_end(&mut buf)?;
                    zip.write_all(&buf)?;
                }
            }
        }

        zip.finish()?;
        Ok(())
    })
    .await?
}

#[allow(clippy::too_many_arguments)]
async fn install_mrpack(
    db: &Database,
    paths: &AppPaths,
    downloader: &DownloadManager,
    archive_path: &Path,
    index: ModrinthPackIndex,
    override_name: Option<String>,
    meta: Option<ModpackLink>,
    concurrency: usize,
    cancel: CancellationToken,
    progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
) -> Result<ModpackInstallResult> {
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

    // Locally imported `.mrpack` files still carry the Modrinth version id, so try
    // to resolve the project for update tracking when the caller did not supply it.
    let link = match meta {
        Some(link) => Some(link),
        None => resolve_modrinth_pack_link(downloader, &index.version_id).await,
    };
    let icon = resolve_modpack_icon(downloader, link.as_ref(), None).await;

    let mut instance = create_instance(
        db,
        paths,
        CreateInstanceRequest {
            name: override_name
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| index.name.clone()),
            description: index.summary.clone().unwrap_or_default(),
            icon,
            mc_version,
            mod_loader,
            loader_version,
            java_path: None,
            min_memory_mb: None,
            max_memory_mb: None,
            jvm_args: None,
            custom_width: None,
            custom_height: None,
        },
    )
    .await?;

    let game_dir = PathBuf::from(&instance.game_dir);
    let install_result: Result<(usize, Vec<String>, Vec<String>)> = async {
        let mut tasks = Vec::new();
        let mut managed_files: Vec<String> = Vec::new();

        for entry in &index.files {
            if entry.env.as_ref().and_then(|e| e.client.as_deref()) == Some("unsupported") {
                continue;
            }
            let Some(url) = entry.downloads.first() else {
                continue;
            };
            let rel = sanitize_relative_path(&entry.path)?;
            managed_files.push(rel_to_manifest_path(&rel));
            let dest = game_dir.join(rel);
            let checksum = entry
                .hashes
                .sha1
                .as_ref()
                .map(|h| Checksum::Sha1(h.clone()));

            tasks.push(DownloadTask {
                url: url.clone(),
                destination: dest,
                checksum,
                expected_size: (entry.file_size > 0).then_some(entry.file_size),
                label: entry.path.clone(),
            });
        }

        let downloaded_files = tasks.len();
        let total_download_bytes: u64 = tasks.iter().filter_map(|t| t.expected_size).sum();
        let first_file = tasks.first().map(|t| t.label.clone()).unwrap_or_default();
        emit_modpack_progress(
            &progress_tx,
            &format!("Installing {}", instance.name),
            downloaded_files,
            0,
            0,
            total_download_bytes,
            &first_file,
        );
        downloader
            .download_batch(
                &format!("Installing {}", instance.name),
                tasks,
                concurrency,
                cancel,
                progress_tx.clone(),
            )
            .await?;

        emit_modpack_progress(&progress_tx, "Extracting overrides", 0, 0, 0, 0, "");
        let archive_clone = archive_path.to_path_buf();
        let game_clone = game_dir.clone();
        let override_files = tokio::task::spawn_blocking(move || {
            extract_overrides_collect(
                &archive_clone,
                &game_clone,
                &["overrides/", "client-overrides/"],
            )
        })
        .await??;
        managed_files.extend(override_files.iter().cloned());

        Ok((downloaded_files, override_files, managed_files))
    }
    .await;

    match install_result {
        Ok((downloaded_files, override_files, managed_files)) => {
            if let Some(link_ref) = link.as_ref() {
                match set_instance_modpack(db, paths, &instance.id, link_ref.clone(), None).await {
                    Ok(updated) => instance = updated,
                    Err(err) => {
                        rollback_failed_instance(db, paths, &instance.id, &err).await;
                        return Err(err);
                    }
                }
            }
            let root_dir = paths.instance_dir(&instance.id)?;
            if let Err(err) = write_modpack_files_manifest(
                &root_dir,
                &manifest_from_link(link.as_ref(), managed_files),
            )
            .await
            {
                rollback_failed_instance(db, paths, &instance.id, &err).await;
                return Err(err);
            }
            Ok(ModpackInstallResult {
                instance,
                downloaded_files,
                extracted_overrides: override_files.len(),
                external_manual_files: Vec::new(),
            })
        }
        Err(err) => {
            rollback_failed_instance(db, paths, &instance.id, &err).await;
            Err(err)
        }
    }
}

/// Removes a freshly created instance when the modpack files could not be installed,
/// so a failed install never leaves a broken half-populated instance behind.
async fn rollback_failed_instance(
    db: &Database,
    paths: &AppPaths,
    instance_id: &str,
    cause: &LauncherError,
) {
    match delete_instance(db, paths, instance_id).await {
        Ok(()) => tracing::warn!(
            instance_id,
            error = %cause,
            "Modpack installation failed; removed the partially installed instance"
        ),
        Err(cleanup_err) => tracing::warn!(
            instance_id,
            error = %cause,
            cleanup_error = %cleanup_err,
            "Modpack installation failed and the partial instance could not be removed"
        ),
    }
}

#[allow(clippy::too_many_arguments)]
async fn install_curseforge_pack(
    db: &Database,
    paths: &AppPaths,
    downloader: &DownloadManager,
    archive_path: &Path,
    manifest: CurseForgePackManifest,
    override_name: Option<String>,
    meta: Option<ModpackLink>,
    concurrency: usize,
    curseforge_api_key: Option<&str>,
    cancel: CancellationToken,
    progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
) -> Result<ModpackInstallResult> {
    let (mod_loader, loader_version) = resolve_cf_loader(&manifest.minecraft.mod_loaders);
    let icon = resolve_modpack_icon(downloader, meta.as_ref(), curseforge_api_key).await;

    let mut instance = create_instance(
        db,
        paths,
        CreateInstanceRequest {
            name: override_name
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| manifest.name.clone()),
            description: manifest
                .author
                .as_ref()
                .map(|a| format!("CurseForge modpack by {a}"))
                .unwrap_or_default(),
            icon,
            mc_version: manifest.minecraft.version.clone(),
            mod_loader,
            loader_version,
            java_path: None,
            min_memory_mb: None,
            max_memory_mb: None,
            jvm_args: None,
            custom_width: None,
            custom_height: None,
        },
    )
    .await?;

    let game_dir = PathBuf::from(&instance.game_dir);
    // downloaded files, override files, managed pack files, external manual files
    type CfInstallOutcome = (usize, Vec<String>, Vec<String>, Vec<String>);
    let install_result: Result<CfInstallOutcome> = async {
        let mut external_manual_files = Vec::new();
        let mut tasks = Vec::new();
        let mut managed_files: Vec<String> = Vec::new();

        if !manifest.files.is_empty() {
            let api_key = curseforge_api_key
                .filter(|k| !k.trim().is_empty())
                .ok_or_else(|| {
                    LauncherError::Validation(
                        "CurseForge API key is required to resolve CurseForge modpack files".into(),
                    )
                })?;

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
                .post("https://api.curseforge.com/v1/mods/files")
                .header("x-api-key", api_key)
                .json(&BatchFilesReq { file_ids })
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;

            for f in resp.data {
                // Never let a mod file name escape the instance's mods directory.
                let safe_file_name = Path::new(&f.file_name)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("mod.jar")
                    .to_string();
                if let Some(url) = f.download_url {
                    managed_files.push(format!("mods/{safe_file_name}"));
                    tasks.push(DownloadTask {
                        url,
                        destination: game_dir.join("mods").join(&safe_file_name),
                        checksum: None,
                        expected_size: (f.file_length > 0).then_some(f.file_length),
                        label: safe_file_name,
                    });
                } else {
                    external_manual_files.push(format!(
                        "{} (CurseForge project {}, file {})",
                        f.file_name, f.mod_id, f.id
                    ));
                }
            }
        }

        let downloaded_files = tasks.len();
        let total_download_bytes: u64 = tasks.iter().filter_map(|t| t.expected_size).sum();
        let first_file = tasks.first().map(|t| t.label.clone()).unwrap_or_default();
        emit_modpack_progress(
            &progress_tx,
            &format!("Installing {}", instance.name),
            downloaded_files,
            0,
            0,
            total_download_bytes,
            &first_file,
        );
        downloader
            .download_batch(
                &format!("Installing {}", instance.name),
                tasks,
                concurrency,
                cancel,
                progress_tx.clone(),
            )
            .await?;

        emit_modpack_progress(&progress_tx, "Extracting overrides", 0, 0, 0, 0, "");
        let overrides_dir = manifest.overrides.trim().trim_matches('/');
        let overrides_dir = if overrides_dir.is_empty() {
            "overrides"
        } else {
            overrides_dir
        };
        let prefix = format!("{overrides_dir}/");
        let archive_clone = archive_path.to_path_buf();
        let game_clone = game_dir.clone();
        let override_files = tokio::task::spawn_blocking(move || {
            extract_overrides_collect(&archive_clone, &game_clone, &[&prefix])
        })
        .await??;
        managed_files.extend(override_files.iter().cloned());

        Ok((
            downloaded_files,
            override_files,
            managed_files,
            external_manual_files,
        ))
    }
    .await;

    match install_result {
        Ok((downloaded_files, override_files, managed_files, external_manual_files)) => {
            if let Some(link) = meta.as_ref() {
                match set_instance_modpack(db, paths, &instance.id, link.clone(), None).await {
                    Ok(updated) => instance = updated,
                    Err(err) => {
                        rollback_failed_instance(db, paths, &instance.id, &err).await;
                        return Err(err);
                    }
                }
            }
            let root_dir = paths.instance_dir(&instance.id)?;
            if let Err(err) = write_modpack_files_manifest(
                &root_dir,
                &manifest_from_link(meta.as_ref(), managed_files),
            )
            .await
            {
                rollback_failed_instance(db, paths, &instance.id, &err).await;
                return Err(err);
            }
            Ok(ModpackInstallResult {
                instance,
                downloaded_files,
                extracted_overrides: override_files.len(),
                external_manual_files,
            })
        }
        Err(err) => {
            rollback_failed_instance(db, paths, &instance.id, &err).await;
            Err(err)
        }
    }
}

pub(super) enum ModpackKind {
    Modrinth(ModrinthPackIndex),
    CurseForge(CurseForgePackManifest),
}

pub(super) fn detect_modpack_kind(archive_path: &Path) -> Result<ModpackKind> {
    let file = std::fs::File::open(archive_path)?;
    let mut archive = zip::ZipArchive::new(file)?;

    if let Ok(mut entry) = archive.by_name("modrinth.index.json") {
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf)?;
        let index: ModrinthPackIndex = serde_json::from_slice(&buf)?;
        return Ok(ModpackKind::Modrinth(index));
    }

    if let Ok(mut entry) = archive.by_name("manifest.json") {
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf)?;
        let manifest: CurseForgePackManifest = serde_json::from_slice(&buf)?;
        return Ok(ModpackKind::CurseForge(manifest));
    }

    Err(LauncherError::Validation(
        "Archive is neither a Modrinth .mrpack nor a CurseForge modpack (missing modrinth.index.json / manifest.json)"
            .to_string(),
    ))
}

/// Extracts every archive entry under one of `prefixes` into `game_dir`,
/// returning the manifest-relative paths (`/`-separated) that were written.
pub(super) fn extract_overrides_collect(
    archive_path: &Path,
    game_dir: &Path,
    prefixes: &[&str],
) -> Result<Vec<String>> {
    let file = std::fs::File::open(archive_path)?;
    let mut archive = zip::ZipArchive::new(file)?;
    let mut written = Vec::new();

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().replace('\\', "/");
        let Some(rel_raw) = prefixes.iter().find_map(|p| name.strip_prefix(p)) else {
            continue;
        };
        let rel = sanitize_relative_path(rel_raw)?;
        let dest = game_dir.join(&rel);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut buf = Vec::new();
        entry.read_to_end(&mut buf)?;
        std::fs::write(dest, buf)?;
        written.push(rel_to_manifest_path(&rel));
    }

    Ok(written)
}

/// Normalizes an already-sanitized relative path for storage in manifests.
pub(super) fn rel_to_manifest_path(rel: &Path) -> String {
    rel.components()
        .filter_map(|c| match c {
            Component::Normal(seg) => Some(seg.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

pub fn sanitize_relative_path(raw: &str) -> Result<PathBuf> {
    let p = Path::new(raw);
    let mut clean = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::Normal(seg) => clean.push(seg),
            Component::CurDir => {}
            _ => {
                return Err(LauncherError::Validation(format!(
                    "Unsafe relative path in modpack archive: {raw}"
                )))
            }
        }
    }
    if clean.as_os_str().is_empty() {
        return Err(LauncherError::Validation(
            "Empty path inside modpack archive".to_string(),
        ));
    }
    Ok(clean)
}

fn resolve_mrpack_loader(deps: &HashMap<String, String>) -> (ModLoader, Option<String>) {
    if let Some(v) = deps.get("fabric-loader") {
        (ModLoader::Fabric, Some(v.clone()))
    } else if let Some(v) = deps.get("quilt-loader") {
        (ModLoader::Quilt, Some(v.clone()))
    } else if let Some(v) = deps.get("neoforge") {
        (ModLoader::NeoForge, Some(v.clone()))
    } else if let Some(v) = deps.get("forge") {
        (ModLoader::Forge, Some(v.clone()))
    } else {
        (ModLoader::Vanilla, None)
    }
}

fn resolve_cf_loader(loaders: &[CfPackLoader]) -> (ModLoader, Option<String>) {
    let primary = loaders
        .iter()
        .find(|l| l.primary)
        .or_else(|| loaders.first());
    let Some(entry) = primary else {
        return (ModLoader::Vanilla, None);
    };
    if let Some(ver) = entry.id.strip_prefix("fabric-") {
        (ModLoader::Fabric, Some(ver.to_string()))
    } else if let Some(ver) = entry.id.strip_prefix("quilt-") {
        (ModLoader::Quilt, Some(ver.to_string()))
    } else if let Some(ver) = entry.id.strip_prefix("neoforge-") {
        (ModLoader::NeoForge, Some(ver.to_string()))
    } else if let Some(ver) = entry.id.strip_prefix("forge-") {
        (ModLoader::Forge, Some(ver.to_string()))
    } else {
        (ModLoader::Vanilla, None)
    }
}

/// Computes SHA-1 and SHA-512 digests for a buffer.
pub fn hash_bytes_sha1_sha512(bytes: &[u8]) -> (String, String) {
    (
        hex::encode(Sha1::digest(bytes)),
        hex::encode(Sha512::digest(bytes)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn installs_mrpack_with_overrides_and_exports_instance() {
        let tmp = tempdir().unwrap();
        let paths = AppPaths::from_root(tmp.path());
        paths.ensure_dirs().await.unwrap();
        let db = Database::open(&paths.db_path).await.unwrap();
        let downloader = DownloadManager::new("aetheris-test/0.1").unwrap();

        let mrpack_path = tmp.path().join("testpack.mrpack");
        {
            let f = std::fs::File::create(&mrpack_path).unwrap();
            let mut zip = zip::ZipWriter::new(f);
            let opts = SimpleFileOptions::default();

            let index = ModrinthPackIndex {
                format_version: 1,
                game: "minecraft".into(),
                version_id: "1.0.0".into(),
                name: "Test Fabric Pack".into(),
                summary: Some("Pack summary".into()),
                files: vec![],
                dependencies: HashMap::from([
                    ("minecraft".into(), "1.21.4".into()),
                    ("fabric-loader".into(), "0.16.10".into()),
                ]),
            };
            zip.start_file("modrinth.index.json", opts).unwrap();
            zip.write_all(&serde_json::to_vec(&index).unwrap()).unwrap();

            zip.start_file("overrides/config/test.cfg", opts).unwrap();
            zip.write_all(b"enabled=true").unwrap();

            zip.start_file("client-overrides/options.txt", opts)
                .unwrap();
            zip.write_all(b"lang:en_us").unwrap();
            zip.finish().unwrap();
        }

        let res = install_modpack_archive(
            &db,
            &paths,
            &downloader,
            &mrpack_path,
            None,
            None,
            4,
            None,
            CancellationToken::new(),
            None,
        )
        .await
        .unwrap();

        assert_eq!(res.instance.mod_loader, ModLoader::Fabric);
        assert_eq!(res.instance.loader_version.as_deref(), Some("0.16.10"));
        assert_eq!(res.extracted_overrides, 2);

        let cfg =
            tokio::fs::read_to_string(Path::new(&res.instance.game_dir).join("config/test.cfg"))
                .await
                .unwrap();
        assert_eq!(cfg, "enabled=true");

        let exported = tmp.path().join("exported.mrpack");
        export_instance_as_mrpack(&db, &res.instance.id, &exported)
            .await
            .unwrap();
        assert!(exported.is_file());
    }

    #[tokio::test]
    async fn reports_loading_phases_while_installing_a_modpack() {
        let tmp = tempdir().unwrap();
        let paths = AppPaths::from_root(tmp.path());
        paths.ensure_dirs().await.unwrap();
        let db = Database::open(&paths.db_path).await.unwrap();
        let downloader = DownloadManager::new("aetheris-test/0.1").unwrap();

        let mrpack_path = tmp.path().join("phases.mrpack");
        {
            let f = std::fs::File::create(&mrpack_path).unwrap();
            let mut zip = zip::ZipWriter::new(f);
            let opts = SimpleFileOptions::default();
            let index = ModrinthPackIndex {
                format_version: 1,
                game: "minecraft".into(),
                version_id: "1.0.0".into(),
                name: "Phase Pack".into(),
                summary: None,
                files: vec![],
                dependencies: HashMap::from([
                    ("minecraft".into(), "1.21.4".into()),
                    ("fabric-loader".into(), "0.16.10".into()),
                ]),
            };
            zip.start_file("modrinth.index.json", opts).unwrap();
            zip.write_all(&serde_json::to_vec(&index).unwrap()).unwrap();
            zip.start_file("overrides/config/a.cfg", opts).unwrap();
            zip.write_all(b"a=1").unwrap();
            zip.finish().unwrap();
        }

        let (tx, mut rx) = mpsc::unbounded_channel();
        install_modpack_archive(
            &db,
            &paths,
            &downloader,
            &mrpack_path,
            None,
            None,
            4,
            None,
            CancellationToken::new(),
            Some(tx),
        )
        .await
        .unwrap();

        let mut events = Vec::new();
        while let Ok(ev) = rx.try_recv() {
            events.push(ev);
        }
        let operations: Vec<&str> = events.iter().map(|e| e.operation.as_str()).collect();
        assert_eq!(operations.first().copied(), Some("Reading modpack archive"));
        assert!(operations.contains(&"Preparing modpack"));
        assert!(operations.contains(&"Installing Phase Pack"));
        assert_eq!(operations.last().copied(), Some("Extracting overrides"));
        // The indeterminate phases signal `total_files == 0` so the UI shows a spinner bar,
        // and the archive-reading phase names the archive for the loading panel.
        let reading = &events[0];
        assert_eq!(reading.total_files, 0);
        assert_eq!(reading.current_file, "phases.mrpack");
        let extracting = events.last().unwrap();
        assert_eq!(extracting.total_files, 0);
    }

    #[test]
    fn rejects_path_traversal_inside_modpack() {
        assert!(sanitize_relative_path("../evil.jar").is_err());
        assert!(sanitize_relative_path("/etc/passwd").is_err());
        assert!(sanitize_relative_path("mods/sodium.jar").is_ok());
    }

    #[tokio::test]
    async fn rolls_back_new_instance_when_modpack_install_fails() {
        let tmp = tempdir().unwrap();
        let paths = AppPaths::from_root(tmp.path());
        paths.ensure_dirs().await.unwrap();
        let db = Database::open(&paths.db_path).await.unwrap();
        let downloader = DownloadManager::new("aetheris-test/0.1").unwrap();

        // The index contains an unsafe file path, so installation fails after the
        // instance row and directory have already been created.
        let mrpack_path = tmp.path().join("broken.mrpack");
        {
            let f = std::fs::File::create(&mrpack_path).unwrap();
            let mut zip = zip::ZipWriter::new(f);
            let opts = SimpleFileOptions::default();
            let index = ModrinthPackIndex {
                format_version: 1,
                game: "minecraft".into(),
                version_id: "1.0.0".into(),
                name: "Broken Pack".into(),
                summary: None,
                files: vec![MrPackFile {
                    path: "../evil.jar".into(),
                    hashes: MrPackHashes {
                        sha1: None,
                        sha512: None,
                    },
                    env: None,
                    downloads: vec!["http://127.0.0.1:9/evil.jar".into()],
                    file_size: 0,
                }],
                dependencies: HashMap::from([("minecraft".into(), "1.21.4".into())]),
            };
            zip.start_file("modrinth.index.json", opts).unwrap();
            zip.write_all(&serde_json::to_vec(&index).unwrap()).unwrap();
            zip.finish().unwrap();
        }

        let err = install_modpack_archive(
            &db,
            &paths,
            &downloader,
            &mrpack_path,
            None,
            None,
            2,
            None,
            CancellationToken::new(),
            None,
        )
        .await
        .unwrap_err();
        assert!(matches!(err, LauncherError::Validation(_)));

        // No half-installed instance (row or directory) may remain.
        let instances = crate::instances::list_instances(&db).await.unwrap();
        assert!(instances.is_empty());
        let mut dirs = tokio::fs::read_dir(&paths.instances_dir).await.unwrap();
        assert!(dirs.next_entry().await.unwrap().is_none());
    }
}
