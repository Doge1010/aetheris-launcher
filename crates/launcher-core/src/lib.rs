//! Core Rust backend engine for Aetheris Minecraft Launcher.
//!
//! Organizes authentication, instance isolation, Mojang downloads, mod loaders,
//! Modrinth/CurseForge mod & modpack management, server pinging, client mod
//! configuration, and launcher self-update checks into a pure-Rust library crate.

pub mod accounts;
pub mod auth;
pub mod client_mod;
pub mod database;
pub mod downloads;
pub mod error;
pub mod filesystem;
pub mod instances;
pub mod java;
pub mod loaders;
pub mod minecraft;
pub mod modpacks;
pub mod mods;
pub mod servers;
pub mod settings;
pub mod system;
pub mod updater;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, Mutex, RwLock};
use tokio_util::sync::CancellationToken;

use accounts::{
    create_offline_account, list_accounts, offline_uuid, remove_account,
    resolve_active_launch_credentials, set_active_account, upsert_microsoft_account,
    AccountSummary, LaunchCredentials,
};
use auth::{
    AuthEndpoints, KeyringTokenVault, MicrosoftAuthClient, PkceAuthSession, TokenVault,
    DEFAULT_MS_CLIENT_ID,
};
use client_mod::{
    client_mod_incompatibility_reason, ensure_bundled_client_mod_jar, sync_client_mod_jar,
};
use database::Database;
use downloads::{DownloadManager, DownloadProgress};
use error::{LauncherError, Result};
use filesystem::{
    delete_instance_file, import_instance_file, list_instance_files, AppPaths,
    InstanceFileCategory, InstanceFileEntry, StorageStats,
};
use instances::{
    create_instance, delete_instance, duplicate_instance, export_instance_zip, get_instance,
    import_instance_zip, list_instances, mark_instance_played, set_instance_icon, update_instance,
    CreateInstanceRequest, InstanceIconUpdate, InstanceSummary, ModpackLink, UpdateInstanceRequest,
};
use java::{
    detect_java_installations, install_java_runtime, select_java_for_version, JavaInstallation,
};
use loaders::{install_and_merge_loader, list_loader_versions, LoaderVersionEntry};
use minecraft::launch::{build_launch_command, LaunchOptions};
use minecraft::manifest::{
    fetch_version_manifest, fetch_version_metadata, VersionManifestV2, VersionMetadata,
};
use minecraft::prepare::{prepare_minecraft_files, PreparedMinecraft};
use minecraft::process::{GameEvent, GameProcessState, GameProcessSummary, ProcessManager};
use modpacks::{
    check_modpack_updates, export_instance_as_mrpack, install_modpack_archive,
    install_modpack_from_url, resolve_modpack_icon, switch_modpack_version, ModpackInstallResult,
    ModpackUpdateStatus,
};
use mods::{
    check_modrinth_updates, finalize_installed_content, import_local_mod_file, install_content,
    install_mod_with_dependencies, list_installed_content, list_installed_mods, list_mod_icons,
    list_project_versions, remove_installed_mod, search_mods, toggle_mod_enabled,
    uninstall_installed_content, ContentType, InstalledContentEntry, InstalledModInfo,
    ModInstallOutcome, ModSearchQuery, ModSearchResult, ModSource, ModUpdateCandidate,
    ModVersionInfo,
};
use servers::{
    delete_server, list_servers, mark_server_played, ping_server, upsert_server, SaveServerRequest,
    SavedServer, ServerPingStatus,
};
use settings::{AppSettings, ModLoader};
use system::SystemOverview;
use updater::{check_for_launcher_updates, UpdateCheckResult};

/// Startup snapshot returned to the desktop UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherBootstrap {
    pub app_version: String,
    pub paths: AppPaths,
    pub storage: StorageStats,
    pub system: SystemOverview,
    pub settings: AppSettings,
    pub accounts: Vec<AccountSummary>,
    pub instances: Vec<InstanceSummary>,
    pub servers: Vec<SavedServer>,
    pub java_installations: Vec<JavaInstallation>,
    pub running_games: Vec<GameProcessSummary>,
    pub schema_version: i64,
}

/// Shared application state owned by the Tauri shell or CLI host.
#[derive(Clone)]
pub struct LauncherContext {
    paths: AppPaths,
    db: Database,
    settings: Arc<RwLock<AppSettings>>,
    downloads: DownloadManager,
    processes: ProcessManager,
    auth: MicrosoftAuthClient,
    active_cancel: Arc<Mutex<Option<CancellationToken>>>,
    pending_pkce: Arc<Mutex<Option<PkceAuthSession>>>,
}

impl LauncherContext {
    /// Initializes directories, SQLite database, migrations, and settings using OS-standard paths.
    pub async fn initialize() -> Result<Self> {
        let paths = AppPaths::discover()?;
        Self::initialize_with_paths(paths).await
    }

    /// Initializes the launcher using explicit paths and the OS keyring vault.
    pub async fn initialize_with_paths(paths: AppPaths) -> Result<Self> {
        Self::initialize_with_vault(paths, Arc::new(KeyringTokenVault)).await
    }

    /// Initializes the launcher with an injected `TokenVault` (useful for tests).
    pub async fn initialize_with_vault(
        paths: AppPaths,
        vault: Arc<dyn TokenVault>,
    ) -> Result<Self> {
        paths.ensure_dirs().await?;
        // Ship the compiled companion client-mod JAR in launcher data so the in-game
        // HUD works out of the box without a local JDK/Gradle toolchain.
        if let Err(err) = ensure_bundled_client_mod_jar(&paths).await {
            tracing::warn!("Failed to extract bundled client mod JAR: {err}");
        }
        let db = Database::open(&paths.db_path).await?;
        let settings = AppSettings::load(&db).await?;
        let downloads = DownloadManager::new(format!(
            "AetherisLauncher/{} (rust-reqwest)",
            env!("CARGO_PKG_VERSION")
        ))?;
        downloads.set_bandwidth_limit_kbps(settings.downloads.bandwidth_limit_kbps);
        downloads.set_parallel_hash_verification(settings.performance.parallel_hash_verification);
        let auth =
            MicrosoftAuthClient::new(downloads.client().clone(), AuthEndpoints::default(), vault);

        tracing::info!(
            data_dir = %paths.data_dir.display(),
            db_path = %paths.db_path.display(),
            "LauncherContext initialized"
        );

        Ok(Self {
            paths,
            db,
            settings: Arc::new(RwLock::new(settings)),
            downloads,
            processes: ProcessManager::new(),
            auth,
            active_cancel: Arc::new(Mutex::new(None)),
            pending_pkce: Arc::new(Mutex::new(None)),
        })
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    pub fn database(&self) -> &Database {
        &self.db
    }

    pub fn downloads(&self) -> &DownloadManager {
        &self.downloads
    }

    pub fn processes(&self) -> &ProcessManager {
        &self.processes
    }

    pub async fn settings(&self) -> AppSettings {
        self.settings.read().await.clone()
    }

    pub async fn update_settings(&self, next: AppSettings) -> Result<AppSettings> {
        next.save(&self.db).await?;
        // Live-apply runtime-consumed settings so users do not need to restart.
        self.downloads
            .set_bandwidth_limit_kbps(next.downloads.bandwidth_limit_kbps);
        self.downloads
            .set_parallel_hash_verification(next.performance.parallel_hash_verification);
        let mut guard = self.settings.write().await;
        *guard = next.clone();
        Ok(next)
    }

    pub async fn reset_settings(&self) -> Result<AppSettings> {
        self.update_settings(AppSettings::default()).await
    }

    /// Returns a copy of the launcher paths with `cache_dir` redirected to the
    /// user-configured download cache location when one is set and creatable.
    pub async fn effective_paths(&self) -> AppPaths {
        let settings = self.settings().await;
        self.effective_paths_for(&settings).await
    }

    async fn effective_paths_for(&self, settings: &AppSettings) -> AppPaths {
        let mut paths = self.paths.clone();
        let Some(custom) = settings
            .downloads
            .download_location
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            return paths;
        };
        let custom_dir = PathBuf::from(custom);
        match tokio::fs::create_dir_all(&custom_dir).await {
            Ok(()) => paths.cache_dir = custom_dir,
            Err(err) => tracing::warn!(
                path = %custom_dir.display(),
                error = %err,
                "Unable to use custom download cache location; falling back to the default cache directory"
            ),
        }
        paths
    }

    /// Computes storage usage using the effective (possibly redirected) cache location.
    pub async fn storage_stats(&self) -> Result<StorageStats> {
        self.effective_paths().await.storage_stats().await
    }

    pub async fn bootstrap(&self) -> Result<LauncherBootstrap> {
        let settings = self.settings().await;
        let effective_paths = self.effective_paths_for(&settings).await;
        let (
            storage,
            accounts,
            instances,
            servers,
            java_installations,
            running_games,
            schema_version,
        ) = tokio::try_join!(
            effective_paths.storage_stats(),
            list_accounts(&self.db),
            list_instances(&self.db),
            list_servers(&self.db),
            async { Ok(self.detect_java().await) },
            async { Ok(self.processes.list().await) },
            self.db.schema_version(),
        )?;

        Ok(LauncherBootstrap {
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            paths: effective_paths,
            storage,
            system: SystemOverview::collect(),
            settings,
            accounts,
            instances,
            servers,
            java_installations,
            running_games,
            schema_version,
        })
    }

    // --- Accounts & Microsoft Authentication (Phase 3) ---

    pub async fn list_accounts(&self) -> Result<Vec<AccountSummary>> {
        list_accounts(&self.db).await
    }

    pub async fn begin_microsoft_pkce_login(&self) -> Result<String> {
        let client_id = self.resolve_ms_client_id().await?;
        let session = self.auth.begin_pkce_login(&client_id).await?;
        let auth_url = session.auth_url.clone();
        *self.pending_pkce.lock().await = Some(session);
        Ok(auth_url)
    }

    pub async fn finish_microsoft_pkce_login(&self) -> Result<AccountSummary> {
        let client_id = self.resolve_ms_client_id().await?;
        let session =
            self.pending_pkce.lock().await.take().ok_or_else(|| {
                LauncherError::Auth("No pending PKCE sign-in session".to_string())
            })?;
        let cancel = self.begin_cancellable().await;
        let profile = self
            .auth
            .finish_pkce_login(&client_id, session, cancel)
            .await;
        self.clear_cancellable().await;
        upsert_microsoft_account(&self.db, &self.auth, profile?).await
    }

    pub async fn create_offline_account(&self, username: &str) -> Result<AccountSummary> {
        create_offline_account(&self.db, username).await
    }

    pub async fn switch_account(&self, account_id: &str) -> Result<AccountSummary> {
        set_active_account(&self.db, account_id).await
    }

    pub async fn remove_account(&self, account_id: &str) -> Result<()> {
        remove_account(&self.db, &self.auth, account_id).await
    }

    // --- Minecraft Engine & Java (Phase 2) ---

    pub async fn fetch_versions(&self, force_refresh: bool) -> Result<VersionManifestV2> {
        let cache_dir = self.effective_paths().await.cache_dir;
        fetch_version_manifest(&self.downloads, &cache_dir, force_refresh).await
    }

    pub async fn detect_java(&self) -> Vec<JavaInstallation> {
        detect_java_installations(&self.paths.java_dir).await
    }

    pub async fn install_java(&self, major_version: u32) -> Result<JavaInstallation> {
        let cancel = self.begin_cancellable().await;
        let res = install_java_runtime(
            &self.downloads,
            &self.paths.java_dir,
            major_version,
            &cancel,
        )
        .await;
        self.clear_cancellable().await;
        res
    }

    pub async fn prepare_version(
        &self,
        version_id: &str,
        progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
    ) -> Result<(VersionMetadata, PreparedMinecraft)> {
        let cancel = self.begin_cancellable().await;
        let res = self
            .prepare_version_inner(version_id, cancel, progress_tx)
            .await;
        self.clear_cancellable().await;
        res
    }

    async fn prepare_version_inner(
        &self,
        version_id: &str,
        cancel: CancellationToken,
        progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
    ) -> Result<(VersionMetadata, PreparedMinecraft)> {
        let settings = self.settings().await;
        let paths = self.effective_paths_for(&settings).await;
        let manifest = fetch_version_manifest(&self.downloads, &paths.cache_dir, false).await?;
        let entry = manifest
            .versions
            .iter()
            .find(|v| v.id == version_id)
            .ok_or_else(|| {
                LauncherError::NotFound(format!("Minecraft version '{version_id}' not found"))
            })?;

        let metadata =
            fetch_version_metadata(&self.downloads, &paths.versions_dir, entry, &cancel).await?;

        let prepared = prepare_minecraft_files(
            &paths,
            &self.downloads,
            &metadata,
            settings.downloads.max_concurrency as usize,
            cancel,
            progress_tx,
        )
        .await?;

        Ok((metadata, prepared))
    }

    /// Rejects a second concurrent launch of the same tracked game. Both instances
    /// and vanilla versions spawn with their display id (instance name / version id)
    /// as `version_id`, so the running process list is the source of truth.
    async fn ensure_no_running_game(&self, version_id: &str) -> Result<()> {
        let running = self
            .processes
            .list()
            .await
            .into_iter()
            .any(|p| p.status == GameProcessState::Running && p.version_id == version_id);
        if running {
            return Err(LauncherError::Validation(format!(
                "{version_id} is already running. Stop it before launching it again."
            )));
        }
        Ok(())
    }

    pub async fn launch_vanilla(
        &self,
        version_id: &str,
        offline_player_name: Option<String>,
        progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
        game_tx: Option<mpsc::UnboundedSender<GameEvent>>,
    ) -> Result<GameProcessSummary> {
        self.ensure_no_running_game(version_id).await?;
        let (metadata, prepared) = self.prepare_version(version_id, progress_tx).await?;
        let settings = self.settings().await;
        let java_bin = self
            .resolve_java_bin(
                prepared.required_java_major,
                settings.minecraft.java_executable.as_deref(),
            )
            .await?;

        let creds = match self
            .resolve_credentials_or_fallback(offline_player_name)
            .await
        {
            Ok(c) => c,
            Err(e) => return Err(e),
        };

        let game_dir = self
            .paths
            .instance_dir(&format!("vanilla-{}", sanitize_id(version_id)))?;

        let spec = build_launch_command(
            &metadata,
            &prepared,
            &settings,
            &LaunchOptions {
                version_id: metadata.id.clone(),
                player_name: creds.player_name,
                player_uuid: creds.player_uuid,
                access_token: creds.access_token,
                user_type: creds.user_type,
                game_dir,
                is_demo: false,
                custom_resolution: Some((
                    settings.minecraft.game_width,
                    settings.minecraft.game_height,
                )),
                server_address: None,
            },
            java_bin,
        )?;

        self.processes.spawn(metadata.id, spec, game_tx).await
    }

    // --- Instances & Mod Loaders (Phase 4) ---

    pub async fn list_instances(&self) -> Result<Vec<InstanceSummary>> {
        list_instances(&self.db).await
    }

    /// Fills in missing modpack logos for instances that were installed before
    /// icon resolution existed (or whose lookup failed at install time). Only
    /// instances with no icon at all and a known modpack source are touched, so
    /// user-picked icons are never overwritten. Network/API failures are skipped.
    pub async fn resolve_missing_instance_icons(&self) -> Result<Vec<InstanceIconUpdate>> {
        let mut missing = Vec::new();
        for instance in list_instances(&self.db).await? {
            let has_icon = instance
                .icon
                .as_deref()
                .map(str::trim)
                .is_some_and(|s| !s.is_empty());
            let project_id = instance
                .modpack_project_id
                .as_deref()
                .map(str::trim)
                .unwrap_or("");
            if has_icon || project_id.is_empty() {
                continue;
            }
            if let Some(source) = instance.modpack_source {
                let project_id = project_id.to_string();
                missing.push((instance, source, project_id));
            }
        }
        if missing.is_empty() {
            return Ok(Vec::new());
        }

        let cf_key = self.resolve_curseforge_key().await;
        let mut updates = Vec::new();
        for (instance, source, project_id) in missing {
            let link = ModpackLink {
                source,
                project_id,
                version_id: instance.modpack_version_id.clone(),
                version_number: instance.modpack_version_number.clone(),
            };
            let Some(icon) =
                resolve_modpack_icon(&self.downloads, Some(&link), cf_key.as_deref()).await
            else {
                continue;
            };
            let icon = icon.trim().to_string();
            if icon.is_empty() {
                continue;
            }
            match set_instance_icon(&self.db, &instance.id, &icon).await {
                Ok(()) => updates.push(InstanceIconUpdate {
                    instance_id: instance.id,
                    icon,
                }),
                Err(err) => {
                    tracing::warn!(instance = %instance.id, error = %err, "Could not save resolved modpack icon");
                }
            }
        }
        Ok(updates)
    }

    pub async fn create_instance(&self, req: CreateInstanceRequest) -> Result<InstanceSummary> {
        create_instance(&self.db, &self.paths, req).await
    }

    pub async fn update_instance(&self, req: UpdateInstanceRequest) -> Result<InstanceSummary> {
        update_instance(&self.db, &self.paths, req).await
    }

    pub async fn duplicate_instance(
        &self,
        id: &str,
        new_name: Option<String>,
    ) -> Result<InstanceSummary> {
        duplicate_instance(&self.db, &self.paths, id, new_name).await
    }

    pub async fn delete_instance(&self, id: &str) -> Result<()> {
        delete_instance(&self.db, &self.paths, id).await
    }

    pub async fn export_instance(&self, id: &str, dest_zip: &Path) -> Result<()> {
        export_instance_zip(&self.db, &self.paths, id, dest_zip).await
    }

    pub async fn import_instance(
        &self,
        src_zip: &Path,
        override_name: Option<String>,
    ) -> Result<InstanceSummary> {
        import_instance_zip(&self.db, &self.paths, src_zip, override_name).await
    }

    pub async fn list_loader_versions(
        &self,
        mc_version: &str,
        loader: ModLoader,
    ) -> Result<Vec<LoaderVersionEntry>> {
        list_loader_versions(&self.downloads, mc_version, loader).await
    }

    pub async fn launch_instance(
        &self,
        instance_id: &str,
        server_address: Option<String>,
        progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
        game_tx: Option<mpsc::UnboundedSender<GameEvent>>,
    ) -> Result<GameProcessSummary> {
        let instance = get_instance(&self.db, instance_id).await?;

        // Refuse to start a second copy of an instance that is already running:
        // two JVMs sharing one .minecraft directory can corrupt saves and configs.
        // Instance processes are tracked by instance name (see `processes.spawn` below).
        self.ensure_no_running_game(&instance.name).await?;

        // Inject (or update) the bundled companion client mod before every launch of a
        // compatible Fabric/Quilt instance, like other launchers install their client:
        //   - compatible (Fabric/Quilt on Minecraft 26.4.x with Fabric API) -> copy the
        //     bundled JAR into mods/ so the in-game HUD and Right Shift menu are available
        //   - incompatible (wrong loader / Minecraft version / no Fabric API) -> skip and
        //     remove any launcher-managed JAR so Fabric never rejects the game with a
        //     dependency error
        // The mod owns <game_dir>/config/aetheris-client.json; HUD, PvP and Survival
        // settings are edited in game with Right Shift.
        let game_dir = Path::new(&instance.game_dir);
        if let Err(err) = ensure_bundled_client_mod_jar(&self.paths).await {
            tracing::warn!("Failed to extract bundled client mod JAR: {err}");
        }
        let is_fabric_family = matches!(instance.mod_loader, ModLoader::Fabric | ModLoader::Quilt);
        if is_fabric_family {
            match client_mod_incompatibility_reason(
                &instance.mc_version,
                instance.mod_loader,
                game_dir,
            ) {
                None => {
                    if let Err(err) = sync_client_mod_jar(&self.paths, game_dir, true).await {
                        tracing::warn!("Failed to sync client mod JAR before launch: {err}");
                    }
                }
                Some(reason) => {
                    tracing::info!("In-game HUD skipped for {}: {reason}", instance.name);
                    if let Err(err) = sync_client_mod_jar(&self.paths, game_dir, false).await {
                        tracing::warn!("Failed to remove incompatible client mod JAR: {err}");
                    }
                }
            }
        }

        let mut settings = self.settings().await;
        if let Some(min) = instance.min_memory_mb {
            settings.minecraft.min_memory_mb = min;
        }
        if let Some(max) = instance.max_memory_mb {
            settings.minecraft.max_memory_mb = max;
        }
        if let Some(args) = &instance.jvm_args {
            settings.minecraft.jvm_args = args.clone();
        }
        let launch_paths = self.effective_paths_for(&settings).await;

        let (base_metadata, base_prepared) = self
            .prepare_version(&instance.mc_version, progress_tx.clone())
            .await?;

        let java_override = instance
            .java_path
            .as_deref()
            .or(settings.minecraft.java_executable.as_deref());
        let java_bin = self
            .resolve_java_bin(base_prepared.required_java_major, java_override)
            .await?;

        let (final_metadata, final_prepared) = if instance.mod_loader != ModLoader::Vanilla {
            let loader_ver = match &instance.loader_version {
                Some(v) => v.clone(),
                None => {
                    let available = self
                        .list_loader_versions(&instance.mc_version, instance.mod_loader)
                        .await?;
                    available
                        .into_iter()
                        .next()
                        .map(|v| v.version)
                        .ok_or_else(|| {
                            LauncherError::NotFound(format!(
                                "No {:?} loader versions available for {}",
                                instance.mod_loader, instance.mc_version
                            ))
                        })?
                }
            };
            let cancel = self.begin_cancellable().await;
            let merged = install_and_merge_loader(
                &launch_paths,
                &self.downloads,
                base_metadata,
                base_prepared,
                instance.mod_loader,
                &loader_ver,
                Some(&java_bin),
                settings.downloads.max_concurrency as usize,
                &cancel,
                progress_tx,
            )
            .await;
            self.clear_cancellable().await;
            merged?
        } else {
            (base_metadata, base_prepared)
        };

        let creds = self.resolve_credentials_or_fallback(None).await?;
        let res = match (instance.custom_width, instance.custom_height) {
            (Some(w), Some(h)) => Some((w, h)),
            _ => Some((
                settings.minecraft.game_width,
                settings.minecraft.game_height,
            )),
        };

        let spec = build_launch_command(
            &final_metadata,
            &final_prepared,
            &settings,
            &LaunchOptions {
                version_id: instance.mc_version.clone(),
                player_name: creds.player_name,
                player_uuid: creds.player_uuid,
                access_token: creds.access_token,
                user_type: creds.user_type,
                game_dir: PathBuf::from(&instance.game_dir),
                is_demo: false,
                custom_resolution: res,
                server_address,
            },
            java_bin,
        )?;

        mark_instance_played(&self.db, &instance.id).await?;
        self.processes.spawn(instance.name, spec, game_tx).await
    }

    // --- Mods & Modpacks (Phases 5 & 6) ---

    pub async fn search_mods(&self, query: &ModSearchQuery) -> Result<Vec<ModSearchResult>> {
        let cf_key = self.resolve_curseforge_key().await;
        search_mods(&self.downloads, query, cf_key.as_deref()).await
    }

    pub async fn list_mod_versions(
        &self,
        source: ModSource,
        project_id: &str,
        mc_version: Option<&str>,
        loader: Option<ModLoader>,
        content_type: Option<ContentType>,
    ) -> Result<Vec<ModVersionInfo>> {
        let cf_key = self.resolve_curseforge_key().await;
        list_project_versions(
            &self.downloads,
            source,
            project_id,
            mc_version,
            loader,
            content_type,
            cf_key.as_deref(),
        )
        .await
    }

    pub async fn install_mod(
        &self,
        instance_id: &str,
        version: &ModVersionInfo,
        progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
    ) -> Result<ModInstallOutcome> {
        let instance = get_instance(&self.db, instance_id).await?;
        let settings = self.settings().await;
        let cf_key = self.resolve_curseforge_key().await;
        let cancel = self.begin_cancellable().await;
        let res = install_mod_with_dependencies(
            &self.downloads,
            Path::new(&instance.game_dir),
            version,
            &instance.mc_version,
            instance.mod_loader,
            settings.downloads.max_concurrency as usize,
            cf_key.as_deref(),
            cancel,
            progress_tx,
        )
        .await;
        self.clear_cancellable().await;
        if res.is_ok() {
            if let Err(err) = finalize_installed_content(
                &self.db,
                Path::new(&instance.game_dir),
                &instance.id,
                ContentType::Mod,
                None,
                version,
            )
            .await
            {
                tracing::warn!(instance = %instance.id, error = %err, "Failed to record installed mod");
            }
        }
        res
    }

    /// Installs a mod, resource pack, shader pack or data pack into an instance.
    ///
    /// `world` selects the target save for data packs; it is ignored for other
    /// content types.
    pub async fn install_content(
        &self,
        instance_id: &str,
        version: &ModVersionInfo,
        content_type: ContentType,
        world: Option<&str>,
        progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
    ) -> Result<ModInstallOutcome> {
        let instance = get_instance(&self.db, instance_id).await?;
        let settings = self.settings().await;
        let cancel = self.begin_cancellable().await;
        let world = (content_type == ContentType::DataPack)
            .then_some(world)
            .flatten();
        let res = install_content(
            &self.downloads,
            Path::new(&instance.game_dir),
            version,
            content_type,
            world,
            settings.downloads.max_concurrency as usize,
            cancel,
            progress_tx,
        )
        .await;
        self.clear_cancellable().await;
        if res.is_ok() {
            if let Err(err) = finalize_installed_content(
                &self.db,
                Path::new(&instance.game_dir),
                &instance.id,
                content_type,
                world,
                version,
            )
            .await
            {
                tracing::warn!(instance = %instance.id, error = %err, "Failed to record installed content");
            }
        }
        res
    }

    /// Lists content previously installed into this instance for a type (and
    /// world for data packs), excluding records whose file was removed.
    pub async fn list_installed_content(
        &self,
        instance_id: &str,
        content_type: ContentType,
        world: Option<&str>,
    ) -> Result<Vec<InstalledContentEntry>> {
        let instance = get_instance(&self.db, instance_id).await?;
        let world = (content_type == ContentType::DataPack)
            .then_some(world)
            .flatten();
        list_installed_content(
            &self.db,
            Path::new(&instance.game_dir),
            &instance.id,
            content_type,
            world,
        )
        .await
    }

    /// Uninstalls content previously installed through the launcher: removes
    /// its file from the instance and forgets the tracking record.
    pub async fn uninstall_content(
        &self,
        instance_id: &str,
        content_type: ContentType,
        world: Option<&str>,
        source: ModSource,
        project_id: &str,
    ) -> Result<Option<String>> {
        let instance = get_instance(&self.db, instance_id).await?;
        let world = (content_type == ContentType::DataPack)
            .then_some(world)
            .flatten();
        uninstall_installed_content(
            &self.db,
            Path::new(&instance.game_dir),
            &instance.id,
            content_type,
            world,
            source,
            project_id,
        )
        .await
    }

    pub async fn list_installed_mods(&self, instance_id: &str) -> Result<Vec<InstalledModInfo>> {
        let instance = get_instance(&self.db, instance_id).await?;
        list_installed_mods(Path::new(&instance.game_dir)).await
    }

    /// Resolves mod thumbnails (project icon URLs) keyed by mod file name.
    pub async fn list_mod_icons(&self, instance_id: &str) -> Result<HashMap<String, String>> {
        let instance = get_instance(&self.db, instance_id).await?;
        let cf_key = self.resolve_curseforge_key().await;
        list_mod_icons(
            &self.db,
            &self.downloads,
            Path::new(&instance.game_dir),
            &instance.id,
            cf_key.as_deref(),
        )
        .await
    }

    pub async fn toggle_mod(
        &self,
        instance_id: &str,
        file_name: &str,
        enabled: bool,
    ) -> Result<String> {
        let instance = get_instance(&self.db, instance_id).await?;
        toggle_mod_enabled(Path::new(&instance.game_dir), file_name, enabled).await
    }

    pub async fn remove_mod(&self, instance_id: &str, file_name: &str) -> Result<()> {
        let instance = get_instance(&self.db, instance_id).await?;
        remove_installed_mod(Path::new(&instance.game_dir), file_name).await
    }

    pub async fn import_local_mod(
        &self,
        instance_id: &str,
        source_jar: &Path,
    ) -> Result<InstalledModInfo> {
        let instance = get_instance(&self.db, instance_id).await?;
        import_local_mod_file(Path::new(&instance.game_dir), source_jar).await
    }

    pub async fn check_mod_updates(&self, instance_id: &str) -> Result<Vec<ModUpdateCandidate>> {
        let instance = get_instance(&self.db, instance_id).await?;
        check_modrinth_updates(
            &self.downloads,
            Path::new(&instance.game_dir),
            &instance.mc_version,
            instance.mod_loader,
        )
        .await
    }

    pub async fn install_modpack_file(
        &self,
        archive_path: &Path,
        override_name: Option<String>,
        progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
    ) -> Result<ModpackInstallResult> {
        let settings = self.settings().await;
        let paths = self.effective_paths_for(&settings).await;
        let cf_key = self.resolve_curseforge_key().await;
        let cancel = self.begin_cancellable().await;
        let res = install_modpack_archive(
            &self.db,
            &paths,
            &self.downloads,
            archive_path,
            override_name,
            None,
            settings.downloads.max_concurrency as usize,
            cf_key.as_deref(),
            cancel,
            progress_tx,
        )
        .await;
        self.clear_cancellable().await;
        res
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn install_modpack_url(
        &self,
        url: &str,
        filename: &str,
        expected_sha1: Option<String>,
        override_name: Option<String>,
        modpack: Option<ModpackLink>,
        progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
    ) -> Result<ModpackInstallResult> {
        let settings = self.settings().await;
        let paths = self.effective_paths_for(&settings).await;
        let cf_key = self.resolve_curseforge_key().await;
        let cancel = self.begin_cancellable().await;
        let res = install_modpack_from_url(
            &self.db,
            &paths,
            &self.downloads,
            url,
            filename,
            expected_sha1,
            override_name,
            modpack,
            settings.downloads.max_concurrency as usize,
            cf_key.as_deref(),
            cancel,
            progress_tx,
        )
        .await;
        self.clear_cancellable().await;
        res
    }

    /// Checks the instance's modpack source for newer versions.
    pub async fn check_modpack_updates(&self, instance_id: &str) -> Result<ModpackUpdateStatus> {
        let instance = get_instance(&self.db, instance_id).await?;
        let cf_key = self.resolve_curseforge_key().await;
        check_modpack_updates(&self.downloads, &instance, cf_key.as_deref()).await
    }

    /// Upgrades or downgrades a modpack-based instance in place to another published
    /// version of the same modpack project.
    pub async fn switch_modpack_version(
        &self,
        instance_id: &str,
        target_version_id: &str,
        progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
    ) -> Result<ModpackInstallResult> {
        let instance = get_instance(&self.db, instance_id).await?;
        let is_running = self
            .processes
            .list()
            .await
            .into_iter()
            .any(|p| p.status == GameProcessState::Running && p.version_id == instance.name);
        if is_running {
            return Err(LauncherError::Validation(
                "Stop the game before changing its modpack version.".to_string(),
            ));
        }
        let settings = self.settings().await;
        let paths = self.effective_paths_for(&settings).await;
        let cf_key = self.resolve_curseforge_key().await;
        let cancel = self.begin_cancellable().await;
        let res = switch_modpack_version(
            &self.db,
            &paths,
            &self.downloads,
            instance_id,
            target_version_id,
            settings.downloads.max_concurrency as usize,
            cf_key.as_deref(),
            cancel,
            progress_tx,
        )
        .await;
        self.clear_cancellable().await;
        res
    }

    pub async fn export_instance_mrpack(
        &self,
        instance_id: &str,
        dest_mrpack: &Path,
    ) -> Result<()> {
        export_instance_as_mrpack(&self.db, instance_id, dest_mrpack).await
    }

    // --- Servers & Files (Phase 7) ---

    pub async fn list_servers(&self) -> Result<Vec<SavedServer>> {
        list_servers(&self.db).await
    }

    pub async fn save_server(&self, req: SaveServerRequest) -> Result<SavedServer> {
        upsert_server(&self.db, req).await
    }

    pub async fn delete_server(&self, id: &str) -> Result<()> {
        delete_server(&self.db, id).await
    }

    pub async fn mark_server_played(&self, id: &str) -> Result<()> {
        mark_server_played(&self.db, id).await
    }

    pub async fn ping_server(&self, address: &str) -> ServerPingStatus {
        ping_server(address).await
    }

    pub async fn list_instance_files(
        &self,
        instance_id: &str,
        category: InstanceFileCategory,
    ) -> Result<Vec<InstanceFileEntry>> {
        let instance = get_instance(&self.db, instance_id).await?;
        list_instance_files(Path::new(&instance.game_dir), category).await
    }

    pub async fn import_instance_file(
        &self,
        instance_id: &str,
        category: InstanceFileCategory,
        source_path: &Path,
    ) -> Result<InstanceFileEntry> {
        let instance = get_instance(&self.db, instance_id).await?;
        import_instance_file(Path::new(&instance.game_dir), category, source_path).await
    }

    pub async fn delete_instance_file(
        &self,
        instance_id: &str,
        category: InstanceFileCategory,
        file_name: &str,
    ) -> Result<()> {
        let instance = get_instance(&self.db, instance_id).await?;
        delete_instance_file(Path::new(&instance.game_dir), category, file_name).await
    }

    // --- Launcher Updater ---

    pub async fn check_updates(&self, repo_slug: &str) -> Result<UpdateCheckResult> {
        check_for_launcher_updates(&self.downloads, repo_slug).await
    }

    // --- Process & Cancellation Controls ---

    pub async fn cancel_active_operation(&self) {
        if let Some(token) = self.active_cancel.lock().await.as_ref() {
            token.cancel();
        }
    }

    pub async fn list_running_games(&self) -> Vec<GameProcessSummary> {
        self.processes.list().await
    }

    pub async fn stop_game(&self, run_id: &str) -> Result<()> {
        self.processes.stop(run_id).await
    }

    // --- Internal Helpers ---

    async fn resolve_ms_client_id(&self) -> Result<String> {
        let settings = self.settings().await;
        let configured = settings
            .integrations
            .microsoft_client_id
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                std::env::var("AETHERIS_MS_CLIENT_ID")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            });
        Ok(configured.unwrap_or_else(|| DEFAULT_MS_CLIENT_ID.to_string()))
    }

    async fn resolve_curseforge_key(&self) -> Option<String> {
        let settings = self.settings().await;
        settings
            .integrations
            .curseforge_api_key
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                std::env::var("AETHERIS_CURSEFORGE_API_KEY")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            })
    }

    async fn resolve_java_bin(
        &self,
        required_major: u32,
        override_path: Option<&str>,
    ) -> Result<PathBuf> {
        let settings = self.settings().await;
        let installed = self.detect_java().await;
        match select_java_for_version(&installed, required_major, override_path) {
            Some(found) => Ok(PathBuf::from(&found.path)),
            None if settings.minecraft.auto_detect_java => {
                let installed_jre = self.install_java(required_major).await?;
                Ok(PathBuf::from(installed_jre.path))
            }
            None => Err(LauncherError::NotFound(format!(
                "Java {required_major} is required and no compatible runtime was found"
            ))),
        }
    }

    async fn resolve_credentials_or_fallback(
        &self,
        offline_player_name: Option<String>,
    ) -> Result<LaunchCredentials> {
        let ms_client_id = self.resolve_ms_client_id().await.ok();
        match resolve_active_launch_credentials(&self.db, &self.auth, ms_client_id.as_deref()).await
        {
            Ok(creds) => Ok(creds),
            Err(LauncherError::Auth(_)) if offline_player_name.is_some() => {
                let name = offline_player_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Player")
                    .to_string();
                Ok(LaunchCredentials {
                    player_uuid: offline_uuid(&name),
                    player_name: name,
                    access_token: "0".to_string(),
                    user_type: "legacy".to_string(),
                })
            }
            Err(err) => Err(err),
        }
    }

    async fn begin_cancellable(&self) -> CancellationToken {
        let token = CancellationToken::new();
        let mut guard = self.active_cancel.lock().await;
        if let Some(prev) = guard.replace(token.clone()) {
            prev.cancel();
        }
        token
    }

    async fn clear_cancellable(&self) {
        *self.active_cancel.lock().await = None;
    }
}

fn sanitize_id(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::MemoryTokenVault;
    use tempfile::tempdir;

    #[tokio::test]
    async fn initializes_context_and_bootstraps_cleanly() {
        let tmp = tempdir().unwrap();
        let ctx = LauncherContext::initialize_with_vault(
            AppPaths::from_root(tmp.path()),
            Arc::new(MemoryTokenVault::default()),
        )
        .await
        .unwrap();

        let boot = ctx.bootstrap().await.unwrap();
        assert_eq!(boot.schema_version, 3);
        assert!(boot.instances.is_empty());
        assert!(boot.accounts.is_empty());
        assert!(boot.system.total_memory_mb > 0);

        let mut updated = boot.settings;
        updated.theme.accent_color = "#8b5cf6".to_string();
        let saved = ctx.update_settings(updated).await.unwrap();
        assert_eq!(saved.theme.accent_color, "#8b5cf6");

        let reset = ctx.reset_settings().await.unwrap();
        assert_eq!(reset.theme.accent_color, "#3b82f6");
    }

    #[tokio::test]
    async fn applies_download_settings_to_runtime_and_effective_paths() {
        let tmp = tempdir().unwrap();
        let ctx = LauncherContext::initialize_with_vault(
            AppPaths::from_root(tmp.path().join("root")),
            Arc::new(MemoryTokenVault::default()),
        )
        .await
        .unwrap();

        let custom_cache = tmp.path().join("custom-downloads");
        let defaults = ctx.settings().await;
        assert_eq!(
            ctx.downloads.bandwidth_limit_kbps(),
            defaults.downloads.bandwidth_limit_kbps
        );
        assert_eq!(
            ctx.downloads.parallel_hash_verification(),
            defaults.performance.parallel_hash_verification
        );
        assert_ne!(ctx.effective_paths().await.cache_dir, custom_cache);

        let mut updated = ctx.settings().await;
        updated.downloads.bandwidth_limit_kbps = Some(768);
        updated.performance.parallel_hash_verification = false;
        updated.downloads.download_location = Some(custom_cache.to_string_lossy().into_owned());
        ctx.update_settings(updated).await.unwrap();

        // Live-applied download runtime settings (no restart needed).
        assert_eq!(ctx.downloads.bandwidth_limit_kbps(), Some(768));
        assert!(!ctx.downloads.parallel_hash_verification());

        // Custom download location redirects the cache directory used by the launcher.
        assert_eq!(ctx.effective_paths().await.cache_dir, custom_cache);
        assert!(custom_cache.is_dir());
        let boot = ctx.bootstrap().await.unwrap();
        assert_eq!(boot.paths.cache_dir, custom_cache);
        assert_eq!(boot.storage.cache_dir, custom_cache.to_string_lossy());
        let stats = ctx.storage_stats().await.unwrap();
        assert_eq!(stats.cache_dir, custom_cache.to_string_lossy());

        // Resetting restores unlimited bandwidth, parallel hashing and the default cache.
        ctx.reset_settings().await.unwrap();
        assert_eq!(
            ctx.downloads.bandwidth_limit_kbps(),
            defaults.downloads.bandwidth_limit_kbps
        );
        assert_eq!(
            ctx.downloads.parallel_hash_verification(),
            defaults.performance.parallel_hash_verification
        );
        assert_eq!(ctx.effective_paths().await.cache_dir, ctx.paths.cache_dir);

        // Relative custom locations are rejected before they can be saved.
        let mut invalid = ctx.settings().await;
        invalid.downloads.download_location = Some("relative/cache".to_string());
        assert!(ctx.update_settings(invalid).await.is_err());
        assert!(ctx.effective_paths().await.cache_dir.is_absolute());
    }

    #[tokio::test]
    async fn only_iconless_modpack_instances_are_queued_for_logo_backfill() {
        let tmp = tempdir().unwrap();
        let ctx = LauncherContext::initialize_with_vault(
            AppPaths::from_root(tmp.path()),
            Arc::new(MemoryTokenVault::default()),
        )
        .await
        .unwrap();

        let base = CreateInstanceRequest {
            name: "Plain".into(),
            description: String::new(),
            icon: None,
            mc_version: "1.21.4".into(),
            mod_loader: ModLoader::Vanilla,
            loader_version: None,
            java_path: None,
            min_memory_mb: None,
            max_memory_mb: None,
            jvm_args: None,
            custom_width: None,
            custom_height: None,
        };
        // Plain instance without a modpack link: nothing to resolve.
        ctx.create_instance(base.clone()).await.unwrap();

        // Modpack instance that already has an icon: must not be overwritten.
        let with_icon = ctx
            .create_instance(CreateInstanceRequest {
                name: "With Icon".into(),
                icon: Some("data:image/png;base64,AAAA".into()),
                ..base.clone()
            })
            .await
            .unwrap();
        instances::set_instance_modpack(
            &ctx.db,
            &ctx.paths,
            &with_icon.id,
            ModpackLink {
                source: mods::ModSource::Modrinth,
                project_id: "1KVo5zza".into(),
                version_id: None,
                version_number: None,
            },
            None,
        )
        .await
        .unwrap();

        // No instance qualifies, so no network lookup is attempted.
        let updates = ctx.resolve_missing_instance_icons().await.unwrap();
        assert!(updates.is_empty());

        let stored = get_instance(&ctx.db, &with_icon.id).await.unwrap();
        assert_eq!(stored.icon.as_deref(), Some("data:image/png;base64,AAAA"));

        // The bare icon-column helper updates only the icon and reports missing ids.
        set_instance_icon(&ctx.db, &with_icon.id, "https://cdn.example/icon.png")
            .await
            .unwrap();
        let stored = get_instance(&ctx.db, &with_icon.id).await.unwrap();
        assert_eq!(stored.icon.as_deref(), Some("https://cdn.example/icon.png"));
        assert_eq!(stored.name, "With Icon");
        assert!(set_instance_icon(&ctx.db, "missing-id", "x").await.is_err());
    }
}
