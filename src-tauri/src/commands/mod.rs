use std::collections::HashMap;
use std::path::PathBuf;

use launcher_core::accounts::AccountSummary;
use launcher_core::downloads::DownloadProgress;
use launcher_core::error::LauncherError;
use launcher_core::filesystem::{InstanceFileCategory, InstanceFileEntry, StorageStats};
use launcher_core::instances::{
    CreateInstanceRequest, InstanceSummary, ModpackLink, UpdateInstanceRequest,
};
use launcher_core::java::JavaInstallation;
use launcher_core::loaders::LoaderVersionEntry;
use launcher_core::minecraft::manifest::VersionManifestV2;
use launcher_core::minecraft::process::{GameEvent, GameProcessSummary};
use launcher_core::modpacks::{ModpackInstallResult, ModpackUpdateStatus};
use launcher_core::mods::{
    ContentType, InstalledContentEntry, InstalledModInfo, ModInstallOutcome, ModSearchQuery,
    ModSearchResult, ModSource, ModVersionInfo,
};
use launcher_core::servers::{SaveServerRequest, SavedServer, ServerPingStatus};
use launcher_core::settings::{AppSettings, ModLoader};
use launcher_core::updater::UpdateCheckResult;
use launcher_core::{LauncherBootstrap, LauncherContext};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::mpsc;

/// Structured IPC error serialized to the React frontend.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandError {
    pub code: &'static str,
    pub message: String,
}

impl From<LauncherError> for CommandError {
    fn from(err: LauncherError) -> Self {
        let code = match &err {
            LauncherError::Io(_) => "IO_ERROR",
            LauncherError::Database(_) => "DATABASE_ERROR",
            LauncherError::Serialization(_) => "SERIALIZATION_ERROR",
            LauncherError::Http(_) => "HTTP_ERROR",
            LauncherError::Archive(_) => "ARCHIVE_ERROR",
            LauncherError::TaskJoin(_) => "TASK_ERROR",
            LauncherError::Validation(_) => "VALIDATION_ERROR",
            LauncherError::NotFound(_) => "NOT_FOUND",
            LauncherError::ChecksumMismatch { .. } => "CHECKSUM_MISMATCH",
            LauncherError::Cancelled => "CANCELLED",
            LauncherError::Process(_) => "PROCESS_ERROR",
            LauncherError::Auth(_) => "AUTH_ERROR",
            LauncherError::NotImplemented(_) => "NOT_IMPLEMENTED",
        };
        Self {
            code,
            message: err.to_string(),
        }
    }
}

/// Allowed directory targets exposed to the frontend opener command.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DirectoryTarget {
    Data,
    Instances,
    Logs,
    Cache,
}

#[tauri::command]
pub async fn bootstrap_launcher(
    ctx: State<'_, LauncherContext>,
) -> Result<LauncherBootstrap, CommandError> {
    ctx.bootstrap().await.map_err(Into::into)
}

#[tauri::command]
pub async fn get_settings(ctx: State<'_, LauncherContext>) -> Result<AppSettings, CommandError> {
    Ok(ctx.settings().await)
}

#[tauri::command]
pub async fn update_settings(
    app: AppHandle,
    ctx: State<'_, LauncherContext>,
    settings: AppSettings,
) -> Result<AppSettings, CommandError> {
    let previous = ctx.settings().await;
    let saved = ctx.update_settings(settings).await?;
    crate::sync_runtime_settings(&app, &previous, &saved);
    Ok(saved)
}

#[tauri::command]
pub async fn reset_settings(
    app: AppHandle,
    ctx: State<'_, LauncherContext>,
) -> Result<AppSettings, CommandError> {
    let previous = ctx.settings().await;
    let saved = ctx.reset_settings().await?;
    crate::sync_runtime_settings(&app, &previous, &saved);
    Ok(saved)
}

#[tauri::command]
pub async fn get_storage_stats(
    ctx: State<'_, LauncherContext>,
) -> Result<StorageStats, CommandError> {
    ctx.storage_stats().await.map_err(Into::into)
}

#[tauri::command]
pub async fn open_launcher_directory(
    app: AppHandle,
    ctx: State<'_, LauncherContext>,
    target: DirectoryTarget,
) -> Result<(), CommandError> {
    let paths = ctx.effective_paths().await;
    let dir = match target {
        DirectoryTarget::Data => &paths.data_dir,
        DirectoryTarget::Instances => &paths.instances_dir,
        DirectoryTarget::Logs => &paths.logs_dir,
        DirectoryTarget::Cache => &paths.cache_dir,
    };
    open_path(&app, &dir.to_string_lossy())
}

#[tauri::command]
pub async fn open_instance_directory(
    app: AppHandle,
    ctx: State<'_, LauncherContext>,
    instance_id: String,
    subfolder: Option<String>,
) -> Result<(), CommandError> {
    let root = ctx.paths().instance_dir(&instance_id)?;
    let game_dir = root.join(".minecraft");
    let target = match subfolder.as_deref() {
        Some("mods") => game_dir.join("mods"),
        Some("resourcepacks") => game_dir.join("resourcepacks"),
        Some("shaderpacks") => game_dir.join("shaderpacks"),
        Some("saves") => game_dir.join("saves"),
        Some("screenshots") => game_dir.join("screenshots"),
        Some("logs") => game_dir.join("logs"),
        Some("config") => game_dir.join("config"),
        _ => game_dir,
    };
    open_path(&app, &target.to_string_lossy())
}

// --- Auth & Accounts ---

#[tauri::command]
pub async fn list_accounts(
    ctx: State<'_, LauncherContext>,
) -> Result<Vec<AccountSummary>, CommandError> {
    ctx.list_accounts().await.map_err(Into::into)
}

#[tauri::command]
pub async fn begin_microsoft_pkce_login(
    app: AppHandle,
    ctx: State<'_, LauncherContext>,
) -> Result<String, CommandError> {
    let url = ctx.begin_microsoft_pkce_login().await?;
    let _ = app.opener().open_url(&url, None::<&str>);
    Ok(url)
}

#[tauri::command]
pub async fn finish_microsoft_pkce_login(
    ctx: State<'_, LauncherContext>,
) -> Result<AccountSummary, CommandError> {
    ctx.finish_microsoft_pkce_login().await.map_err(Into::into)
}

/// Stops an in-flight Microsoft sign-in (loopback wait).
#[tauri::command]
pub async fn cancel_microsoft_login(ctx: State<'_, LauncherContext>) -> Result<(), CommandError> {
    ctx.cancel_active_operation().await;
    Ok(())
}

#[tauri::command]
pub async fn create_offline_account(
    ctx: State<'_, LauncherContext>,
    username: String,
) -> Result<AccountSummary, CommandError> {
    ctx.create_offline_account(&username)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn switch_account(
    ctx: State<'_, LauncherContext>,
    account_id: String,
) -> Result<AccountSummary, CommandError> {
    ctx.switch_account(&account_id).await.map_err(Into::into)
}

#[tauri::command]
pub async fn remove_account(
    ctx: State<'_, LauncherContext>,
    account_id: String,
) -> Result<(), CommandError> {
    ctx.remove_account(&account_id).await.map_err(Into::into)
}

// --- Minecraft Engine & Java ---

#[tauri::command]
pub async fn fetch_version_manifest(
    ctx: State<'_, LauncherContext>,
    force_refresh: bool,
) -> Result<VersionManifestV2, CommandError> {
    ctx.fetch_versions(force_refresh).await.map_err(Into::into)
}

#[tauri::command]
pub async fn detect_java_installations(
    ctx: State<'_, LauncherContext>,
) -> Result<Vec<JavaInstallation>, CommandError> {
    Ok(ctx.detect_java().await)
}

#[tauri::command]
pub async fn install_java_runtime(
    ctx: State<'_, LauncherContext>,
    major_version: u32,
) -> Result<JavaInstallation, CommandError> {
    ctx.install_java(major_version).await.map_err(Into::into)
}

#[tauri::command]
pub async fn prepare_minecraft_version(
    app: AppHandle,
    ctx: State<'_, LauncherContext>,
    version_id: String,
) -> Result<(), CommandError> {
    let progress_tx = spawn_progress_bridge(app);
    ctx.prepare_version(&version_id, Some(progress_tx))
        .await
        .map(|_| ())
        .map_err(Into::into)
}

#[tauri::command]
pub async fn launch_vanilla_game(
    app: AppHandle,
    ctx: State<'_, LauncherContext>,
    version_id: String,
    player_name: Option<String>,
) -> Result<GameProcessSummary, CommandError> {
    let progress_tx = spawn_progress_bridge(app.clone());
    let game_tx = spawn_game_event_bridge(app);
    ctx.launch_vanilla(&version_id, player_name, Some(progress_tx), Some(game_tx))
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn cancel_active_download(ctx: State<'_, LauncherContext>) -> Result<(), CommandError> {
    ctx.cancel_active_operation().await;
    Ok(())
}

#[tauri::command]
pub async fn list_running_games(
    ctx: State<'_, LauncherContext>,
) -> Result<Vec<GameProcessSummary>, CommandError> {
    Ok(ctx.list_running_games().await)
}

#[tauri::command]
pub async fn stop_running_game(
    ctx: State<'_, LauncherContext>,
    run_id: String,
) -> Result<(), CommandError> {
    ctx.stop_game(&run_id).await.map_err(Into::into)
}

// --- Instances & Loaders ---

#[tauri::command]
pub async fn list_instances(
    ctx: State<'_, LauncherContext>,
) -> Result<Vec<InstanceSummary>, CommandError> {
    ctx.list_instances().await.map_err(Into::into)
}

#[tauri::command]
pub async fn create_instance(
    ctx: State<'_, LauncherContext>,
    request: CreateInstanceRequest,
) -> Result<InstanceSummary, CommandError> {
    ctx.create_instance(request).await.map_err(Into::into)
}

#[tauri::command]
pub async fn update_instance(
    ctx: State<'_, LauncherContext>,
    request: UpdateInstanceRequest,
) -> Result<InstanceSummary, CommandError> {
    ctx.update_instance(request).await.map_err(Into::into)
}

#[tauri::command]
pub async fn duplicate_instance(
    ctx: State<'_, LauncherContext>,
    instance_id: String,
    new_name: Option<String>,
) -> Result<InstanceSummary, CommandError> {
    ctx.duplicate_instance(&instance_id, new_name)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn delete_instance(
    ctx: State<'_, LauncherContext>,
    instance_id: String,
) -> Result<(), CommandError> {
    ctx.delete_instance(&instance_id).await.map_err(Into::into)
}

#[tauri::command]
pub async fn export_instance(
    ctx: State<'_, LauncherContext>,
    instance_id: String,
    dest_zip: String,
) -> Result<(), CommandError> {
    ctx.export_instance(&instance_id, &PathBuf::from(dest_zip))
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn import_instance(
    ctx: State<'_, LauncherContext>,
    src_zip: String,
    override_name: Option<String>,
) -> Result<InstanceSummary, CommandError> {
    ctx.import_instance(&PathBuf::from(src_zip), override_name)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn list_loader_versions(
    ctx: State<'_, LauncherContext>,
    mc_version: String,
    loader: ModLoader,
) -> Result<Vec<LoaderVersionEntry>, CommandError> {
    ctx.list_loader_versions(&mc_version, loader)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn launch_instance(
    app: AppHandle,
    ctx: State<'_, LauncherContext>,
    instance_id: String,
    server_address: Option<String>,
) -> Result<GameProcessSummary, CommandError> {
    let progress_tx = spawn_progress_bridge(app.clone());
    let game_tx = spawn_game_event_bridge(app);
    ctx.launch_instance(
        &instance_id,
        server_address,
        Some(progress_tx),
        Some(game_tx),
    )
    .await
    .map_err(Into::into)
}

// --- Mods & Modpacks ---

#[tauri::command]
pub async fn search_mods(
    ctx: State<'_, LauncherContext>,
    query: ModSearchQuery,
) -> Result<Vec<ModSearchResult>, CommandError> {
    ctx.search_mods(&query).await.map_err(Into::into)
}

#[tauri::command]
pub async fn list_mod_versions(
    ctx: State<'_, LauncherContext>,
    source: ModSource,
    project_id: String,
    mc_version: Option<String>,
    loader: Option<ModLoader>,
    content_type: Option<ContentType>,
) -> Result<Vec<ModVersionInfo>, CommandError> {
    ctx.list_mod_versions(
        source,
        &project_id,
        mc_version.as_deref(),
        loader,
        content_type,
    )
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub async fn install_mod(
    app: AppHandle,
    ctx: State<'_, LauncherContext>,
    instance_id: String,
    version: ModVersionInfo,
) -> Result<ModInstallOutcome, CommandError> {
    let progress_tx = spawn_progress_bridge(app);
    ctx.install_mod(&instance_id, &version, Some(progress_tx))
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn install_content(
    app: AppHandle,
    ctx: State<'_, LauncherContext>,
    instance_id: String,
    version: ModVersionInfo,
    content_type: ContentType,
    world: Option<String>,
) -> Result<ModInstallOutcome, CommandError> {
    let progress_tx = spawn_progress_bridge(app);
    ctx.install_content(
        &instance_id,
        &version,
        content_type,
        world.as_deref(),
        Some(progress_tx),
    )
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub async fn list_installed_content(
    ctx: State<'_, LauncherContext>,
    instance_id: String,
    content_type: ContentType,
    world: Option<String>,
) -> Result<Vec<InstalledContentEntry>, CommandError> {
    ctx.list_installed_content(&instance_id, content_type, world.as_deref())
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn uninstall_content(
    ctx: State<'_, LauncherContext>,
    instance_id: String,
    content_type: ContentType,
    world: Option<String>,
    source: ModSource,
    project_id: String,
) -> Result<Option<String>, CommandError> {
    ctx.uninstall_content(
        &instance_id,
        content_type,
        world.as_deref(),
        source,
        &project_id,
    )
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub async fn list_installed_mods(
    ctx: State<'_, LauncherContext>,
    instance_id: String,
) -> Result<Vec<InstalledModInfo>, CommandError> {
    ctx.list_installed_mods(&instance_id)
        .await
        .map_err(Into::into)
}

/// Resolves project icon URLs for installed mods, keyed by mod file name.
#[tauri::command]
pub async fn list_mod_icons(
    ctx: State<'_, LauncherContext>,
    instance_id: String,
) -> Result<HashMap<String, String>, CommandError> {
    ctx.list_mod_icons(&instance_id).await.map_err(Into::into)
}

#[tauri::command]
pub async fn toggle_mod(
    ctx: State<'_, LauncherContext>,
    instance_id: String,
    file_name: String,
    enabled: bool,
) -> Result<String, CommandError> {
    ctx.toggle_mod(&instance_id, &file_name, enabled)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn remove_mod(
    ctx: State<'_, LauncherContext>,
    instance_id: String,
    file_name: String,
) -> Result<(), CommandError> {
    ctx.remove_mod(&instance_id, &file_name)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn import_local_mod(
    ctx: State<'_, LauncherContext>,
    instance_id: String,
    source_jar: String,
) -> Result<InstalledModInfo, CommandError> {
    ctx.import_local_mod(&instance_id, &PathBuf::from(source_jar))
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn install_modpack_file(
    app: AppHandle,
    ctx: State<'_, LauncherContext>,
    archive_path: String,
    override_name: Option<String>,
) -> Result<ModpackInstallResult, CommandError> {
    let progress_tx = spawn_progress_bridge(app);
    ctx.install_modpack_file(
        &PathBuf::from(archive_path),
        override_name,
        Some(progress_tx),
    )
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub async fn install_modpack_url(
    app: AppHandle,
    ctx: State<'_, LauncherContext>,
    url: String,
    filename: String,
    expected_sha1: Option<String>,
    override_name: Option<String>,
    modpack: Option<ModpackLink>,
) -> Result<ModpackInstallResult, CommandError> {
    let progress_tx = spawn_progress_bridge(app);
    ctx.install_modpack_url(
        &url,
        &filename,
        expected_sha1,
        override_name,
        modpack,
        Some(progress_tx),
    )
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub async fn check_modpack_updates(
    ctx: State<'_, LauncherContext>,
    instance_id: String,
) -> Result<ModpackUpdateStatus, CommandError> {
    ctx.check_modpack_updates(&instance_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn switch_modpack_version(
    app: AppHandle,
    ctx: State<'_, LauncherContext>,
    instance_id: String,
    version_id: String,
) -> Result<ModpackInstallResult, CommandError> {
    let progress_tx = spawn_progress_bridge(app);
    ctx.switch_modpack_version(&instance_id, &version_id, Some(progress_tx))
        .await
        .map_err(Into::into)
}

/// Resolves and stores missing modpack logos for existing instances, returning
/// only the icons that were newly filled in.
#[tauri::command]
pub async fn resolve_instance_icons(
    ctx: State<'_, LauncherContext>,
) -> Result<Vec<launcher_core::instances::InstanceIconUpdate>, CommandError> {
    ctx.resolve_missing_instance_icons()
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn export_instance_mrpack(
    ctx: State<'_, LauncherContext>,
    instance_id: String,
    dest_mrpack: String,
) -> Result<(), CommandError> {
    ctx.export_instance_mrpack(&instance_id, &PathBuf::from(dest_mrpack))
        .await
        .map_err(Into::into)
}

// --- Servers & Files ---

#[tauri::command]
pub async fn list_servers(
    ctx: State<'_, LauncherContext>,
) -> Result<Vec<SavedServer>, CommandError> {
    ctx.list_servers().await.map_err(Into::into)
}

#[tauri::command]
pub async fn save_server(
    ctx: State<'_, LauncherContext>,
    request: SaveServerRequest,
) -> Result<SavedServer, CommandError> {
    ctx.save_server(request).await.map_err(Into::into)
}

#[tauri::command]
pub async fn delete_server(
    ctx: State<'_, LauncherContext>,
    server_id: String,
) -> Result<(), CommandError> {
    ctx.delete_server(&server_id).await.map_err(Into::into)
}

#[tauri::command]
pub async fn ping_server(
    ctx: State<'_, LauncherContext>,
    address: String,
) -> Result<ServerPingStatus, CommandError> {
    Ok(ctx.ping_server(&address).await)
}

#[tauri::command]
pub async fn launch_server(
    app: AppHandle,
    ctx: State<'_, LauncherContext>,
    server_id: String,
    instance_id: String,
    address: String,
) -> Result<GameProcessSummary, CommandError> {
    ctx.mark_server_played(&server_id).await?;
    let progress_tx = spawn_progress_bridge(app.clone());
    let game_tx = spawn_game_event_bridge(app);
    ctx.launch_instance(
        &instance_id,
        Some(address),
        Some(progress_tx),
        Some(game_tx),
    )
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub async fn list_instance_files(
    ctx: State<'_, LauncherContext>,
    instance_id: String,
    category: InstanceFileCategory,
) -> Result<Vec<InstanceFileEntry>, CommandError> {
    ctx.list_instance_files(&instance_id, category)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn import_instance_file(
    ctx: State<'_, LauncherContext>,
    instance_id: String,
    category: InstanceFileCategory,
    source_path: String,
) -> Result<InstanceFileEntry, CommandError> {
    ctx.import_instance_file(&instance_id, category, &PathBuf::from(source_path))
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn delete_instance_file(
    ctx: State<'_, LauncherContext>,
    instance_id: String,
    category: InstanceFileCategory,
    file_name: String,
) -> Result<(), CommandError> {
    ctx.delete_instance_file(&instance_id, category, &file_name)
        .await
        .map_err(Into::into)
}

// --- Launcher Updater ---

#[tauri::command]
pub async fn check_launcher_updates(
    ctx: State<'_, LauncherContext>,
    repo_slug: String,
) -> Result<UpdateCheckResult, CommandError> {
    ctx.check_updates(&repo_slug).await.map_err(Into::into)
}

fn open_path(app: &AppHandle, path_str: &str) -> Result<(), CommandError> {
    app.opener()
        .open_path(path_str, None::<&str>)
        .map_err(|err| CommandError {
            code: "OPENER_ERROR",
            message: err.to_string(),
        })
}

fn spawn_progress_bridge(app: AppHandle) -> mpsc::UnboundedSender<DownloadProgress> {
    let (tx, mut rx) = mpsc::unbounded_channel::<DownloadProgress>();
    tauri::async_runtime::spawn(async move {
        // Remember the last operation label so the UI can clear exactly the
        // banner that finished when the command drops its sender.
        let mut last_operation: Option<String> = None;
        while let Some(progress) = rx.recv().await {
            last_operation = Some(progress.operation.clone());
            let _ = app.emit("download-progress", progress);
        }
        if let Some(operation) = last_operation {
            let _ = app.emit("download-progress-end", operation);
        }
    });
    tx
}

fn spawn_game_event_bridge(app: AppHandle) -> mpsc::UnboundedSender<GameEvent> {
    let (tx, mut rx) = mpsc::unbounded_channel();
    tauri::async_runtime::spawn(async move {
        while let Some(event) = rx.recv().await {
            let _ = app.emit("game-event", event);
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_launcher_errors_to_structured_codes() {
        let err = CommandError::from(LauncherError::Validation("bad color".to_string()));
        assert_eq!(err.code, "VALIDATION_ERROR");
        assert!(err.message.contains("bad color"));

        let auth = CommandError::from(LauncherError::Auth("no xbox".to_string()));
        assert_eq!(auth.code, "AUTH_ERROR");

        let cancelled = CommandError::from(LauncherError::Cancelled);
        assert_eq!(cancelled.code, "CANCELLED");

        let mismatch = CommandError::from(LauncherError::ChecksumMismatch {
            path: "client.jar".into(),
            expected: "aaa".into(),
            actual: "bbb".into(),
        });
        assert_eq!(mismatch.code, "CHECKSUM_MISMATCH");
    }
}
