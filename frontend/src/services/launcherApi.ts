import { invoke } from "@tauri-apps/api/core";
import type {
  AccountSummary,
  AppSettings,
  ContentType,
  CreateInstanceRequest,
  DirectoryTarget,
  GameProcessSummary,
  InstanceFileCategory,
  InstanceFileEntry,
  InstanceIconUpdate,
  InstanceSummary,
  InstalledContentEntry,
  InstalledModInfo,
  JavaInstallation,
  LauncherBootstrap,
  LoaderVersionEntry,
  ModInstallOutcome,
  ModLoader,
  ModSearchQuery,
  ModSearchResult,
  ModSource,
  ModVersionInfo,
  ModpackInstallResult,
  ModpackLink,
  ModpackUpdateStatus,
  SaveServerRequest,
  SavedServer,
  ServerPingStatus,
  StorageStats,
  UpdateCheckResult,
  UpdateInstanceRequest,
  VersionManifestV2,
} from "../types/launcher";

export interface IpcError {
  code?: string;
  message: string;
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function normalizeError(err: unknown): IpcError {
  if (typeof err === "object" && err !== null && "message" in err) {
    const e = err as { code?: string; message: unknown };
    return {
      code: e.code,
      message: String(e.message),
    };
  }
  return { message: String(err) };
}

async function callIpc<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauriRuntime()) {
    throw {
      code: "NO_TAURI_RUNTIME",
      message:
        "Desktop backend unavailable. Launch the app via Tauri (`cargo tauri dev`) to connect to Rust services.",
    } satisfies IpcError;
  }

  try {
    return await invoke<T>(command, args);
  } catch (err) {
    throw normalizeError(err);
  }
}

export const launcherApi = {
  bootstrap: () => callIpc<LauncherBootstrap>("bootstrap_launcher"),
  getSettings: () => callIpc<AppSettings>("get_settings"),
  updateSettings: (settings: AppSettings) =>
    callIpc<AppSettings>("update_settings", { settings }),
  resetSettings: () => callIpc<AppSettings>("reset_settings"),
  getStorageStats: () => callIpc<StorageStats>("get_storage_stats"),
  openDirectory: (target: DirectoryTarget) =>
    callIpc<void>("open_launcher_directory", { target }),
  openInstanceDirectory: (instanceId: string, subfolder?: string) =>
    callIpc<void>("open_instance_directory", { instanceId, subfolder }),

  // Accounts & Microsoft Auth
  listAccounts: () => callIpc<AccountSummary[]>("list_accounts"),
  beginMicrosoftPkceLogin: () => callIpc<string>("begin_microsoft_pkce_login"),
  finishMicrosoftPkceLogin: () =>
    callIpc<AccountSummary>("finish_microsoft_pkce_login"),
  cancelMicrosoftLogin: () => callIpc<void>("cancel_microsoft_login"),
  createOfflineAccount: (username: string) =>
    callIpc<AccountSummary>("create_offline_account", { username }),
  switchAccount: (accountId: string) =>
    callIpc<AccountSummary>("switch_account", { accountId }),
  removeAccount: (accountId: string) =>
    callIpc<void>("remove_account", { accountId }),

  // Minecraft Engine & Java
  fetchVersionManifest: (forceRefresh = false) =>
    callIpc<VersionManifestV2>("fetch_version_manifest", { forceRefresh }),
  detectJava: () => callIpc<JavaInstallation[]>("detect_java_installations"),
  installJavaRuntime: (majorVersion: number) =>
    callIpc<JavaInstallation>("install_java_runtime", { majorVersion }),
  launchVanillaGame: (versionId: string, playerName?: string) =>
    callIpc<GameProcessSummary>("launch_vanilla_game", { versionId, playerName }),
  cancelActiveDownload: () => callIpc<void>("cancel_active_download"),
  listRunningGames: () => callIpc<GameProcessSummary[]>("list_running_games"),
  stopRunningGame: (runId: string) =>
    callIpc<void>("stop_running_game", { runId }),

  // Instances & Mod Loaders
  listInstances: () => callIpc<InstanceSummary[]>("list_instances"),
  /** Fills in missing modpack logos for existing instances (returns only new ones). */
  resolveInstanceIcons: () =>
    callIpc<InstanceIconUpdate[]>("resolve_instance_icons"),
  createInstance: (request: CreateInstanceRequest) =>
    callIpc<InstanceSummary>("create_instance", { request }),
  updateInstance: (request: UpdateInstanceRequest) =>
    callIpc<InstanceSummary>("update_instance", { request }),
  duplicateInstance: (instanceId: string, newName?: string) =>
    callIpc<InstanceSummary>("duplicate_instance", { instanceId, newName }),
  deleteInstance: (instanceId: string) =>
    callIpc<void>("delete_instance", { instanceId }),
  exportInstance: (instanceId: string, destZip: string) =>
    callIpc<void>("export_instance", { instanceId, destZip }),
  importInstance: (srcZip: string, overrideName?: string) =>
    callIpc<InstanceSummary>("import_instance", { srcZip, overrideName }),
  listLoaderVersions: (mcVersion: string, loader: ModLoader) =>
    callIpc<LoaderVersionEntry[]>("list_loader_versions", { mcVersion, loader }),
  launchInstance: (instanceId: string, serverAddress?: string) =>
    callIpc<GameProcessSummary>("launch_instance", { instanceId, serverAddress }),

  // Mods & Modpacks
  searchMods: (query: ModSearchQuery) =>
    callIpc<ModSearchResult[]>("search_mods", { query }),
  listModVersions: (
    source: ModSource,
    projectId: string,
    mcVersion?: string,
    loader?: ModLoader,
    contentType?: ContentType
  ) =>
    callIpc<ModVersionInfo[]>("list_mod_versions", {
      source,
      projectId,
      mcVersion,
      loader,
      contentType,
    }),
  installMod: (instanceId: string, version: ModVersionInfo) =>
    callIpc<ModInstallOutcome>("install_mod", { instanceId, version }),
  /** Installs mods, resource packs, shaders or data packs (with a target `world` for data packs). */
  installContent: (
    instanceId: string,
    version: ModVersionInfo,
    contentType: ContentType,
    world?: string
  ) =>
    callIpc<ModInstallOutcome>("install_content", {
      instanceId,
      version,
      contentType,
      world,
    }),
  /** Content installed through the launcher for this instance/type (and world for data packs). */
  listInstalledContent: (
    instanceId: string,
    contentType: ContentType,
    world?: string
  ) =>
    callIpc<InstalledContentEntry[]>("list_installed_content", {
      instanceId,
      contentType,
      world,
    }),
  /** Removes launcher-installed content from the instance and forgets its record. */
  uninstallContent: (
    instanceId: string,
    contentType: ContentType,
    world: string | undefined,
    source: ModSource,
    projectId: string
  ) =>
    callIpc<string | null>("uninstall_content", {
      instanceId,
      contentType,
      world,
      source,
      projectId,
    }),
  listInstalledMods: (instanceId: string) =>
    callIpc<InstalledModInfo[]>("list_installed_mods", { instanceId }),
  /** Project icon URLs for installed mods, keyed by mod JAR file name. */
  listModIcons: (instanceId: string) =>
    callIpc<Record<string, string>>("list_mod_icons", { instanceId }),
  toggleMod: (instanceId: string, fileName: string, enabled: boolish) =>
    callIpc<string>("toggle_mod", { instanceId, fileName, enabled }),
  removeMod: (instanceId: string, fileName: string) =>
    callIpc<void>("remove_mod", { instanceId, fileName }),
  importLocalMod: (instanceId: string, sourceJar: string) =>
    callIpc<InstalledModInfo>("import_local_mod", { instanceId, sourceJar }),
  installModpackFile: (archivePath: string, overrideName?: string) =>
    callIpc<ModpackInstallResult>("install_modpack_file", {
      archivePath,
      overrideName,
    }),
  installModpackUrl: (
    url: string,
    filename: string,
    expectedSha1?: string,
    overrideName?: string,
    modpack?: ModpackLink
  ) =>
    callIpc<ModpackInstallResult>("install_modpack_url", {
      url,
      filename,
      expectedSha1,
      overrideName,
      modpack,
    }),
  checkModpackUpdates: (instanceId: string) =>
    callIpc<ModpackUpdateStatus>("check_modpack_updates", { instanceId }),
  switchModpackVersion: (instanceId: string, versionId: string) =>
    callIpc<ModpackInstallResult>("switch_modpack_version", {
      instanceId,
      versionId,
    }),
  exportInstanceMrpack: (instanceId: string, destMrpack: string) =>
    callIpc<void>("export_instance_mrpack", { instanceId, destMrpack }),

  // Servers & Files
  listServers: () => callIpc<SavedServer[]>("list_servers"),
  saveServer: (request: SaveServerRequest) =>
    callIpc<SavedServer>("save_server", { request }),
  deleteServer: (serverId: string) =>
    callIpc<void>("delete_server", { serverId }),
  pingServer: (address: string) =>
    callIpc<ServerPingStatus>("ping_server", { address }),
  launchServer: (serverId: string, instanceId: string, address: string) =>
    callIpc<GameProcessSummary>("launch_server", {
      serverId,
      instanceId,
      address,
    }),
  listInstanceFiles: (instanceId: string, category: InstanceFileCategory) =>
    callIpc<InstanceFileEntry[]>("list_instance_files", {
      instanceId,
      category,
    }),
  importInstanceFile: (
    instanceId: string,
    category: InstanceFileCategory,
    sourcePath: string
  ) =>
    callIpc<InstanceFileEntry>("import_instance_file", {
      instanceId,
      category,
      sourcePath,
    }),
  deleteInstanceFile: (
    instanceId: string,
    category: InstanceFileCategory,
    fileName: string
  ) =>
    callIpc<void>("delete_instance_file", {
      instanceId,
      category,
      fileName,
    }),

  // Launcher Updater
  checkLauncherUpdates: (repoSlug: string) =>
    callIpc<UpdateCheckResult>("check_launcher_updates", { repoSlug }),
};

type boolish = boolean;
