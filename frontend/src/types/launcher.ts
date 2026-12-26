export type ThemeMode = "dark" | "light" | "system";
export type ModLoader = "vanilla" | "fabric" | "forge" | "neoforge" | "quilt";
export type NavRoute = "home" | "instances" | "modpacks" | "mods" | "servers" | "settings";
export type InstanceTab =
  | "mods"
  | "content"
  | "updates"
  | "files"
  | "settings";

/** Content kinds that can be browsed and installed into an instance. */
export type ContentType = "mod" | "resourcepack" | "shader" | "datapack";

/** Optional deep-link target passed when navigating between pages. */
export interface NavFocus {
  instanceId?: string;
  tab?: InstanceTab;
}

/** One-shot request for the Instances page to open a specific instance/tab. */
export interface InstanceFocusRequest {
  instanceId: string;
  tab?: InstanceTab;
  nonce: number;
}
export type DirectoryTarget = "data" | "instances" | "logs" | "cache";
export type InstanceFileCategory =
  | "mods"
  | "resourcePacks"
  | "shaderPacks"
  | "saves"
  | "screenshots"
  | "logs"
  | "config";

export interface ThemeSettings {
  mode: ThemeMode;
  accentColor: string;
  customBackgroundPath: string | null;
  reducedMotion: boolean;
}

export interface GeneralSettings {
  language: string;
  launchOnStartup: boolean;
  closeToTray: boolean;
  sidebarCompact: boolean;
}

export interface MinecraftDefaults {
  defaultVersion: string;
  defaultLoader: ModLoader;
  defaultInstanceId: string | null;
  javaExecutable: string | null;
  autoDetectJava: boolean;
  minMemoryMb: number;
  maxMemoryMb: number;
  jvmArgs: string;
  gameWidth: number;
  gameHeight: number;
  fullscreen: boolean;
}

export interface DownloadSettings {
  downloadLocation: string | null;
  maxConcurrency: number;
  bandwidthLimitKbps: number | null;
}

export interface PerformanceSettings {
  lowBackgroundUsage: boolean;
  parallelHashVerification: boolean;
}

export interface IntegrationSettings {
  microsoftClientId: string | null;
  curseforgeApiKey: string | null;
  updateRepo: string | null;
}

export interface AppSettings {
  theme: ThemeSettings;
  general: GeneralSettings;
  minecraft: MinecraftDefaults;
  downloads: DownloadSettings;
  performance: PerformanceSettings;
  integrations: IntegrationSettings;
}

export interface AppPaths {
  dataDir: string;
  configDir: string;
  cacheDir: string;
  instancesDir: string;
  assetsDir: string;
  librariesDir: string;
  versionsDir: string;
  javaDir: string;
  logsDir: string;
  dbPath: string;
}

export interface StorageStats {
  dataDir: string;
  cacheDir: string;
  instancesBytes: number;
  cacheBytes: number;
  totalManagedBytes: number;
}

export interface SystemOverview {
  osName: string;
  osVersion: string;
  arch: string;
  totalMemoryMb: number;
  availableMemoryMb: number;
  cpuCores: number;
}

export interface AccountSummary {
  id: string;
  username: string;
  mcUuid: string;
  accountType: "microsoft" | "offline";
  isActive: boolean;
  lastUsedAt: string | null;
}

export interface InstanceSummary {
  id: string;
  name: string;
  description: string;
  icon: string | null;
  mcVersion: string;
  modLoader: ModLoader;
  loaderVersion: string | null;
  gameDir: string;
  javaPath: string | null;
  minMemoryMb: number | null;
  maxMemoryMb: number | null;
  jvmArgs: string | null;
  customWidth: number | null;
  customHeight: number | null;
  lastPlayedAt: string | null;
  totalPlaytimeSecs: number;
  modpackSource: ModSource | null;
  modpackProjectId: string | null;
  modpackVersionId: string | null;
  modpackVersionNumber: string | null;
}

/** An instance icon that was resolved after install (e.g. a modpack logo). */
export interface InstanceIconUpdate {
  instanceId: string;
  icon: string;
}

export interface CreateInstanceRequest {
  name: string;
  description: string;
  icon: string | null;
  mcVersion: string;
  modLoader: ModLoader;
  loaderVersion: string | null;
  javaPath: string | null;
  minMemoryMb: number | null;
  maxMemoryMb: number | null;
  jvmArgs: string | null;
  customWidth: number | null;
  customHeight: number | null;
}

export interface UpdateInstanceRequest extends CreateInstanceRequest {
  id: string;
}

export interface LoaderVersionEntry {
  version: string;
  stable: boolean;
}

export interface SavedServer {
  id: string;
  name: string;
  address: string;
  description: string;
  icon: string | null;
  instanceId: string | null;
  lastPlayedAt: string | null;
}

export interface SaveServerRequest {
  id: string | null;
  name: string;
  address: string;
  description: string;
  icon: string | null;
  instanceId: string | null;
}

export interface ServerPingStatus {
  online: boolean;
  latencyMs: number | null;
  playersOnline: number | null;
  playersMax: number | null;
  versionName: string | null;
  motd: string | null;
  favicon: string | null;
  error: string | null;
}

export interface JavaInstallation {
  path: string;
  majorVersion: number;
  versionString: string;
  vendor: string;
  arch: string;
  isManaged: boolean;
}

export interface VersionManifestEntry {
  id: string;
  type: "release" | "snapshot" | "old_beta" | "old_alpha" | string;
  url: string;
  time: string;
  releaseTime: string;
  sha1: string;
  complianceLevel: number;
}

export interface VersionManifestV2 {
  latest: {
    release: string;
    snapshot: string;
  };
  versions: VersionManifestEntry[];
}

export interface DownloadProgress {
  operation: string;
  totalFiles: number;
  completedFiles: number;
  downloadedBytes: number;
  totalBytes: number;
  currentFile: string;
}

export type GameProcessState =
  | { state: "running" }
  | { state: "exitedCleanly"; exit_code: number }
  | { state: "crashed"; exit_code: number }
  | { state: "terminated" };

export interface GameProcessSummary {
  runId: string;
  versionId: string;
  pid: number | null;
  startedAt: string;
  status: GameProcessState;
  recentLogs: string[];
}

export type GameEvent =
  | {
      kind: "log";
      runId: string;
      stream: string;
      line: string;
      timestamp: string;
    }
  | ({ kind: "status" } & GameProcessSummary);

export type ModSource = "modrinth" | "curseforge";
export type ModSearchFilterSource = "all" | "modrinth" | "curseforge";
export type ModSortBy = "relevance" | "downloads" | "updated";

export interface ModSearchQuery {
  query: string;
  mcVersion: string | null;
  loader: ModLoader | null;
  sort: ModSortBy;
  source: ModSearchFilterSource;
  projectType: ContentType | "modpack";
  offset: number;
  limit: number;
}

export interface ModSearchResult {
  source: ModSource;
  id: string;
  slug: string;
  title: string;
  description: string;
  author: string;
  iconUrl: string | null;
  downloads: number;
  categories: string[];
  galleryUrls: string[];
  webUrl: string;
}

export interface ModDependencyRef {
  projectId: string;
  versionId: string | null;
  dependencyType: string;
}

export interface ModVersionInfo {
  source: ModSource;
  projectId: string;
  versionId: string;
  name: string;
  versionNumber: string;
  gameVersions: string[];
  loaders: string[];
  downloadUrl: string | null;
  filename: string;
  sha1: string | null;
  sha512: string | null;
  size: number;
  dependencies: ModDependencyRef[];
  externalDownloadRequired: boolean;
}

export interface InstalledModInfo {
  fileName: string;
  enabled: boolean;
  modId: string | null;
  name: string;
  version: string | null;
  description: string | null;
  authors: string[];
  sha1: string;
  sha512: string;
  sizeBytes: number;
}

export interface ModpackLink {
  source: ModSource;
  projectId: string;
  versionId: string | null;
  versionNumber: string | null;
}

export interface ModpackVersion {
  versionId: string;
  versionNumber: string;
  name: string;
  versionType: string | null;
  published: string | null;
  gameVersions: string[];
  loaders: string[];
  downloadUrl: string | null;
  filename: string;
  sha1: string | null;
  size: number;
  changelog: string | null;
  externalDownloadRequired: boolean;
}

export interface ModpackUpdateStatus {
  linked: boolean;
  source: ModSource | null;
  projectId: string | null;
  projectSlug: string | null;
  projectTitle: string | null;
  projectUrl: string | null;
  currentVersionId: string | null;
  currentVersionNumber: string | null;
  currentVersionFound: boolean;
  latestVersionId: string | null;
  latestVersionNumber: string | null;
  updateAvailable: boolean;
  versions: ModpackVersion[];
}

export interface ModInstallOutcome {
  installedFiles: string[];
  resolvedDependencies: string[];
  warnings: string[];
  externalLinks: string[];
  /** Files already present in the destination (same content) that were not duplicated. */
  alreadyInstalled: string[];
}

/** Content previously installed into an instance through the launcher. */
export interface InstalledContentEntry {
  source: ModSource;
  projectId: string;
  versionId: string;
  fileName: string;
}

export interface ModpackInstallResult {
  instance: InstanceSummary;
  downloadedFiles: number;
  extractedOverrides: number;
  externalManualFiles: string[];
}

export interface InstanceFileEntry {
  name: string;
  isDir: boolean;
  sizeBytes: number;
  path: string;
}

export interface UpdateCheckResult {
  currentVersion: string;
  latestVersion: string;
  updateAvailable: boolean;
  releaseUrl: string;
  releaseNotes: string;
  publishedAt: string;
}

export interface LauncherBootstrap {
  appVersion: string;
  paths: AppPaths;
  storage: StorageStats;
  system: SystemOverview;
  settings: AppSettings;
  accounts: AccountSummary[];
  instances: InstanceSummary[];
  servers: SavedServer[];
  javaInstallations: JavaInstallation[];
  runningGames: GameProcessSummary[];
  schemaVersion: number;
}
