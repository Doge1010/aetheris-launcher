import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Copy,
  Download,
  ExternalLink,
  FileText,
  FolderArchive,
  FolderOpen,
  Globe,
  Image as ImageIcon,
  Loader2,
  Package,
  PackagePlus,
  Palette,
  Play,
  Plus,
  Puzzle,
  RefreshCw,
  Save,
  Settings,
  Sparkles,
  Square,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { InstanceContentBrowser } from "../components/InstanceContentBrowser";
import { ModIcon } from "../components/ModIcon";
import { launcherApi } from "../services/launcherApi";
import type {
  DownloadProgress,
  GameProcessSummary,
  InstanceFileCategory,
  InstanceFileEntry,
  InstanceFocusRequest,
  InstanceSummary,
  InstanceTab,
  InstalledModInfo,
  LoaderVersionEntry,
  ModLoader,
  ModpackUpdateStatus,
  ModpackVersion,
  NavFocus,
  NavRoute,
} from "../types/launcher";

interface InstancesPageProps {
  instances: InstanceSummary[];
  defaultVersion: string;
  launching: boolean;
  launchingInstanceId: string | null;
  downloadProgress: DownloadProgress | null;
  runningGames: GameProcessSummary[];
  /** Maps a running process (runId) to the instance it was launched from. */
  runInstances: Record<string, string>;
  /** One-shot deep-link request (e.g. "Manage Mods" from the Modpacks page). */
  focusRequest: InstanceFocusRequest | null;
  onRefreshInstances: () => Promise<void>;
  onLaunchInstance: (id: string) => void;
  onStopGame: (runId: string) => void;
  onCancelDownload: () => void;
  onNavigate: (route: NavRoute, focus?: NavFocus) => void;
  onError: (msg: string) => void;
}

const TABS: Array<{ id: InstanceTab; label: string; icon: typeof Puzzle }> = [
  { id: "mods", label: "Mods", icon: Puzzle },
  { id: "content", label: "Add Content", icon: PackagePlus },
  { id: "updates", label: "Updates", icon: RefreshCw },
  { id: "files", label: "Files", icon: FolderOpen },
  { id: "settings", label: "Settings", icon: Settings },
];

const LOADERS: ModLoader[] = ["vanilla", "fabric", "forge", "neoforge", "quilt"];

const FILE_CATEGORIES: InstanceFileCategory[] = [
  "resourcePacks",
  "shaderPacks",
  "saves",
  "screenshots",
  "logs",
  "config",
];

const FILE_CATEGORY_ICONS: Record<InstanceFileCategory, typeof Palette> = {
  mods: Puzzle,
  resourcePacks: Palette,
  shaderPacks: Sparkles,
  saves: Globe,
  screenshots: ImageIcon,
  logs: FileText,
  config: Settings,
};

const INPUT =
  "rounded-xl border border-zinc-200/80 bg-surface-0 px-3 py-2 text-xs outline-none focus:border-accent dark:border-white/[0.08]";

/**
 * Per-instance Mods-tab cache (installed mods + resolved thumbnails), kept in
 * memory and persisted to localStorage. Hydrating state from it means the mod
 * count and thumbnails are correct the moment the page opens instead of
 * flashing 0 / empty and popping in after a fetch; the backend is still
 * revalidated silently in the background.
 */
interface CachedInstanceDetails {
  mods: InstalledModInfo[];
  icons: Record<string, string>;
  /** File-name signature of the mods the icons were resolved for. */
  iconsKey: string;
}

const INSTANCE_DETAILS_STORAGE_KEY = "aetheris.instanceDetailsCache.v1";
const EMPTY_MODS: InstalledModInfo[] = [];
const EMPTY_ICONS: Record<string, string> = {};

function modsSignature(mods: InstalledModInfo[]): string {
  return mods.map((m) => m.fileName).join("|");
}

function normalizeCachedMods(value: unknown): InstalledModInfo[] {
  if (!Array.isArray(value)) return [];
  const mods: InstalledModInfo[] = [];
  for (const item of value) {
    if (!item || typeof item !== "object") continue;
    const m = item as Partial<InstalledModInfo>;
    if (typeof m.fileName !== "string" || typeof m.name !== "string") continue;
    mods.push({
      fileName: m.fileName,
      enabled: m.enabled !== false,
      modId: typeof m.modId === "string" ? m.modId : null,
      name: m.name,
      version: typeof m.version === "string" ? m.version : null,
      description: typeof m.description === "string" ? m.description : null,
      authors: Array.isArray(m.authors)
        ? m.authors.filter((a): a is string => typeof a === "string")
        : [],
      sha1: typeof m.sha1 === "string" ? m.sha1 : "",
      sha512: typeof m.sha512 === "string" ? m.sha512 : "",
      sizeBytes:
        typeof m.sizeBytes === "number" && Number.isFinite(m.sizeBytes)
          ? m.sizeBytes
          : 0,
    });
  }
  return mods;
}

function normalizeCachedIcons(value: unknown): Record<string, string> {
  const icons: Record<string, string> = {};
  if (!value || typeof value !== "object") return icons;
  for (const [fileName, url] of Object.entries(
    value as Record<string, unknown>
  )) {
    if (typeof url === "string" && url) icons[fileName] = url;
  }
  return icons;
}

function readInstanceDetailsCache(): Record<string, CachedInstanceDetails> {
  const result: Record<string, CachedInstanceDetails> = {};
  if (typeof window === "undefined") return result;
  try {
    const raw = window.localStorage.getItem(INSTANCE_DETAILS_STORAGE_KEY);
    if (!raw) return result;
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return result;
    for (const [id, rawEntry] of Object.entries(
      parsed as Record<string, unknown>
    )) {
      if (!rawEntry || typeof rawEntry !== "object") continue;
      const entry = rawEntry as Record<string, unknown>;
      const mods = normalizeCachedMods(entry.mods);
      if (mods.length === 0) continue;
      const icons = normalizeCachedIcons(entry.icons);
      const iconsKey =
        typeof entry.iconsKey === "string" &&
        entry.iconsKey === modsSignature(mods) &&
        Object.keys(icons).length > 0
          ? entry.iconsKey
          : "";
      result[id] = { mods, icons: iconsKey ? icons : {}, iconsKey };
    }
  } catch {
    // Corrupt or unavailable storage: start with an empty cache.
  }
  return result;
}

const instanceDetailsCache = readInstanceDetailsCache();

function persistInstanceDetailsCache(): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.setItem(
      INSTANCE_DETAILS_STORAGE_KEY,
      JSON.stringify(instanceDetailsCache)
    );
  } catch {
    // Storage full/unavailable: the in-memory cache still works this session.
  }
}

/** Store a fresh mod list, keeping thumbnails when the file list is unchanged. */
function rememberInstanceMods(
  instanceId: string,
  mods: InstalledModInfo[]
): CachedInstanceDetails {
  const previous = instanceDetailsCache[instanceId];
  const sameFiles = Boolean(
    previous && modsSignature(previous.mods) === modsSignature(mods)
  );
  const entry: CachedInstanceDetails =
    sameFiles && previous
      ? { ...previous, mods }
      : { mods, icons: {}, iconsKey: "" };
  instanceDetailsCache[instanceId] = entry;
  persistInstanceDetailsCache();
  return entry;
}

/** Store resolved thumbnails only if the cached file list still matches. */
function rememberInstanceIcons(
  instanceId: string,
  icons: Record<string, string>,
  key: string
): void {
  const current = instanceDetailsCache[instanceId];
  if (!current || current.iconsKey === key) return;
  if (modsSignature(current.mods) !== key) return;
  // Don't remember an empty result (e.g. offline lookup); retry next visit.
  if (Object.keys(icons).length === 0) return;
  instanceDetailsCache[instanceId] = { ...current, icons, iconsKey: key };
  persistInstanceDetailsCache();
}

const warmedInstances = new Set<string>();

/**
 * Warm the Mods-tab cache (installed mods + thumbnails) for every instance
 * once per app run, as soon as the instance list is available. By the time the
 * user opens an instance its mod count and rows are already cached, so even
 * the first visit after launch renders the real count immediately.
 */
export function warmInstanceDetailsCache(
  instances: ReadonlyArray<{ id: string }>
): void {
  for (const { id } of instances) {
    if (!id || warmedInstances.has(id)) continue;
    warmedInstances.add(id);
    void (async () => {
      try {
        const modsList = await launcherApi.listInstalledMods(id);
        const entry = rememberInstanceMods(id, modsList);
        const key = modsSignature(entry.mods);
        if (!key || entry.iconsKey === key) return;
        const icons = await launcherApi.listModIcons(id);
        rememberInstanceIcons(id, icons, key);
      } catch {
        // Try again next time the instance list changes.
        warmedInstances.delete(id);
      }
    })();
  }
}

/** Instance icons are either an emoji / 1–2 characters or an image URL. */
function isImageIcon(icon: string | null | undefined): boolean {
  return Boolean(icon && /^(https?:\/\/|data:image\/)/i.test(icon.trim()));
}

/** Instance avatar: shows the image URL when set, otherwise the emoji or initial. */
function InstanceAvatar({
  icon,
  name,
  size = "md",
}: {
  icon: string | null;
  name: string;
  size?: "md" | "lg";
}) {
  const dims =
    size === "lg"
      ? "h-11 w-11 rounded-xl text-lg"
      : "h-10 w-10 rounded-xl text-sm";
  if (isImageIcon(icon)) {
    return (
      <img
        src={icon!.trim()}
        alt=""
        className={`${dims} shrink-0 bg-accent/15 object-cover`}
      />
    );
  }
  return (
    <span
      className={`${dims} flex shrink-0 items-center justify-center bg-accent/15 font-bold text-accent`}
    >
      {icon && icon.length <= 2 ? icon : name.slice(0, 1).toUpperCase()}
    </span>
  );
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function formatPackDate(iso: string): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  return date.toLocaleDateString([], {
    year: "numeric",
    month: "short",
    day: "numeric",
  });
}

function parseOptionalInt(value: string): number | null {
  const trimmed = value.trim();
  if (!trimmed) return null;
  const parsed = Number(trimmed);
  return Number.isFinite(parsed) && parsed > 0 ? Math.round(parsed) : null;
}

export function InstancesPage({
  instances,
  defaultVersion,
  launching,
  launchingInstanceId,
  downloadProgress,
  runningGames,
  runInstances,
  focusRequest,
  onRefreshInstances,
  onLaunchInstance,
  onStopGame,
  onCancelDownload,
  onNavigate,
  onError,
}: InstancesPageProps) {
  const [selectedId, setSelectedId] = useState<string | null>(
    focusRequest?.instanceId ?? instances[0]?.id ?? null
  );
  const [tab, setTab] = useState<InstanceTab>(focusRequest?.tab ?? "mods");
  const [showCreate, setShowCreate] = useState(false);
  const [showImport, setShowImport] = useState(false);

  // Create / import forms
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [mcVersion, setMcVersion] = useState(defaultVersion);
  const [loader, setLoader] = useState<ModLoader>("fabric");
  const [loaderVersions, setLoaderVersions] = useState<LoaderVersionEntry[]>([]);
  const [loaderVersion, setLoaderVersion] = useState<string>("");
  const [importZipPath, setImportZipPath] = useState("");
  const [importName, setImportName] = useState("");

  // Selected instance state. Installed mods + thumbnails are seeded from the
  // persisted cache so the Mods tab shows the real count immediately.
  const [detailsById, setDetailsById] = useState<
    Record<string, CachedInstanceDetails>
  >(() => ({ ...instanceDetailsCache }));
  const modIconsToken = useRef(0);
  const [fileCategory, setFileCategory] =
    useState<InstanceFileCategory>("resourcePacks");
  const [files, setFiles] = useState<InstanceFileEntry[]>([]);
  const [importPath, setImportPath] = useState("");
  const [localModPath, setLocalModPath] = useState("");
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [confirmFile, setConfirmFile] = useState<string | null>(null);
  const [confirmMod, setConfirmMod] = useState<string | null>(null);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  // Updates tab (modpack version manager) state
  const [packStatus, setPackStatus] = useState<ModpackUpdateStatus | null>(null);
  const [packChecking, setPackChecking] = useState(false);
  const [packChecked, setPackChecked] = useState(false);
  const [packError, setPackError] = useState<string | null>(null);
  const [packCheckedAt, setPackCheckedAt] = useState<string | null>(null);
  const [versionFilter, setVersionFilter] = useState("");
  const [expandedChangelog, setExpandedChangelog] = useState<string | null>(
    null
  );
  // Version the user picked and is confirming before the switch runs.
  const [pendingSwitch, setPendingSwitch] = useState<ModpackVersion | null>(
    null
  );
  const [switching, setSwitching] = useState(false);
  const [switchError, setSwitchError] = useState<string | null>(null);
  const packRequestRef = useRef(0);
  const switchConfirmRef = useRef<HTMLDivElement | null>(null);
  const appliedFocusNonce = useRef<number | null>(
    focusRequest?.nonce ?? null
  );

  // Edit form (settings tab)
  const [editName, setEditName] = useState("");
  const [editDescription, setEditDescription] = useState("");
  const [editIcon, setEditIcon] = useState("");
  const [editMcVersion, setEditMcVersion] = useState("");
  const [editLoader, setEditLoader] = useState<ModLoader>("fabric");
  const [editLoaderVersion, setEditLoaderVersion] = useState("");
  const [editLoaderVersions, setEditLoaderVersions] = useState<LoaderVersionEntry[]>([]);
  const [editJava, setEditJava] = useState("");
  const [editMinMem, setEditMinMem] = useState("");
  const [editMaxMem, setEditMaxMem] = useState("");
  const [editJvmArgs, setEditJvmArgs] = useState("");
  const [editWidth, setEditWidth] = useState("");
  const [editHeight, setEditHeight] = useState("");
  const [exportPath, setExportPath] = useState("");

  const selected =
    instances.find((i) => i.id === selectedId) ?? instances[0] ?? null;
  const selectedDetails = selected ? detailsById[selected.id] : undefined;
  const installedMods = selectedDetails?.mods ?? EMPTY_MODS;
  const modsKey = modsSignature(installedMods);
  const modIcons =
    selectedDetails && selectedDetails.iconsKey === modsKey
      ? selectedDetails.icons
      : EMPTY_ICONS;

  // Apply a deep-link focus request (e.g. "Manage Mods" from Modpacks) once.
  useEffect(() => {
    if (!focusRequest || appliedFocusNonce.current === focusRequest.nonce) {
      return;
    }
    appliedFocusNonce.current = focusRequest.nonce;
    setSelectedId(focusRequest.instanceId);
    if (focusRequest.tab) setTab(focusRequest.tab);
  }, [focusRequest]);

  useEffect(() => {
    if (!showCreate || loader === "vanilla") {
      setLoaderVersions([]);
      setLoaderVersion("");
      return;
    }
    void (async () => {
      try {
        const list = await launcherApi.listLoaderVersions(mcVersion, loader);
        setLoaderVersions(list);
        setLoaderVersion(list[0]?.version ?? "");
      } catch (err) {
        onError((err as { message: string }).message);
      }
    })();
  }, [showCreate, mcVersion, loader, onError]);

  // Loader versions for the edit form.
  useEffect(() => {
    if (tab !== "settings" || !selected || editLoader === "vanilla") {
      setEditLoaderVersions([]);
      return;
    }
    void (async () => {
      try {
        const list = await launcherApi.listLoaderVersions(
          editMcVersion,
          editLoader
        );
        setEditLoaderVersions(list);
      } catch (err) {
        onError((err as { message: string }).message);
      }
    })();
  }, [tab, selected, editMcVersion, editLoader, onError]);

  // Hydrate the edit form whenever a different instance is selected.
  useEffect(() => {
    if (!selected) return;
    setEditName(selected.name);
    setEditDescription(selected.description);
    setEditIcon(selected.icon ?? "");
    setEditMcVersion(selected.mcVersion);
    setEditLoader(selected.modLoader);
    setEditLoaderVersion(selected.loaderVersion ?? "");
    setEditJava(selected.javaPath ?? "");
    setEditMinMem(selected.minMemoryMb?.toString() ?? "");
    setEditMaxMem(selected.maxMemoryMb?.toString() ?? "");
    setEditJvmArgs(selected.jvmArgs ?? "");
    setEditWidth(selected.customWidth?.toString() ?? "");
    setEditHeight(selected.customHeight?.toString() ?? "");
    setExportPath(`${selected.gameDir}/../${selected.id}.mrpack`);
  }, [selected]);

  // Key the refetch on the instance id + file category only (not on the
  // `instances` array/object identity) so parent re-renders don't reload it.
  const selectedInstanceId = selected?.id ?? null;
  const loadSelectedDetails = useCallback(async () => {
    if (!selectedInstanceId) return;
    try {
      const [modsList, fileList] = await Promise.all([
        launcherApi.listInstalledMods(selectedInstanceId),
        launcherApi.listInstanceFiles(selectedInstanceId, fileCategory),
      ]);
      const entry = rememberInstanceMods(selectedInstanceId, modsList);
      setDetailsById((prev) => ({ ...prev, [selectedInstanceId]: entry }));
      setFiles(fileList);
    } catch (err) {
      onError((err as { message: string }).message);
    }
  }, [selectedInstanceId, fileCategory, onError]);

  // Runs on mount / instance switch / category change. When cached mods are
  // already on screen this refresh is silent and only heals stale data.
  useEffect(() => {
    void loadSelectedDetails();
  }, [loadSelectedDetails]);

  // Resolve mod thumbnails whenever the selected instance's mod files change.
  // Cached thumbnails matching the file list render immediately and skip the
  // network; otherwise fetch once and remember the result.
  useEffect(() => {
    const token = ++modIconsToken.current;
    const instanceId = selected?.id ?? null;
    if (!instanceId || !modsKey) return;
    const cached = instanceDetailsCache[instanceId];
    if (cached && cached.iconsKey === modsKey) return;
    launcherApi
      .listModIcons(instanceId)
      .then((icons) => {
        if (modIconsToken.current !== token) return;
        rememberInstanceIcons(instanceId, icons, modsKey);
        setDetailsById((prev) => {
          const current = prev[instanceId];
          if (!current || modsSignature(current.mods) !== modsKey) return prev;
          if (current.iconsKey === modsKey) return prev;
          return {
            ...prev,
            [instanceId]: { ...current, icons, iconsKey: modsKey },
          };
        });
      })
      .catch(() => {
        // Thumbnails are cosmetic; rows keep their letter fallback.
      });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [selected?.id, modsKey]);

  // Drag-and-drop local .jar (mods) or files (files tab) directly onto the window.
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;
    void getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type !== "drop" || !selected) return;
        const paths = event.payload.paths;
        void (async () => {
          try {
            if (tab === "mods") {
              const jars = paths.filter((p) => p.toLowerCase().endsWith(".jar"));
              if (jars.length === 0) {
                onError("Drop .jar mod files to import them into this instance.");
                return;
              }
              for (const jar of jars) {
                const info = await launcherApi.importLocalMod(selected.id, jar);
                setStatusMsg(`Imported ${info.name}`);
              }
            } else if (tab === "files") {
              for (const path of paths) {
                await launcherApi.importInstanceFile(
                  selected.id,
                  fileCategory,
                  path
                );
              }
              setStatusMsg(`Imported ${paths.length} file(s) into ${fileCategory}`);
            } else {
              return;
            }
            await loadSelectedDetails();
          } catch (err) {
            onError((err as { message: string }).message);
          }
        })();
      })
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch(() => undefined);
    return () => {
      disposed = true;
      if (unlisten) unlisten();
    };
  }, [tab, selected, fileCategory, loadSelectedDetails, onError]);

  async function handleCreate(e: React.FormEvent) {
    e.preventDefault();
    try {
      const created = await launcherApi.createInstance({
        name: name.trim(),
        description: description.trim(),
        icon: null,
        mcVersion: mcVersion.trim(),
        modLoader: loader,
        loaderVersion: loader === "vanilla" ? null : loaderVersion || null,
        javaPath: null,
        minMemoryMb: null,
        maxMemoryMb: null,
        jvmArgs: null,
        customWidth: null,
        customHeight: null,
      });
      setShowCreate(false);
      setName("");
      setDescription("");
      await onRefreshInstances();
      setSelectedId(created.id);
      setStatusMsg(`Created instance "${created.name}"`);
    } catch (err) {
      onError((err as { message: string }).message);
    }
  }

  async function handleImport(e: React.FormEvent) {
    e.preventDefault();
    if (!importZipPath.trim()) return;
    setBusy(true);
    try {
      const imported = await launcherApi.importInstance(
        importZipPath.trim(),
        importName.trim() || undefined
      );
      setShowImport(false);
      setImportZipPath("");
      setImportName("");
      await onRefreshInstances();
      setSelectedId(imported.id);
      setStatusMsg(`Imported instance "${imported.name}"`);
    } catch (err) {
      onError((err as { message: string }).message);
    } finally {
      setBusy(false);
    }
  }

  async function handleSaveSettings(e: React.FormEvent) {
    e.preventDefault();
    if (!selected) return;
    setBusy(true);
    try {
      const updated = await launcherApi.updateInstance({
        id: selected.id,
        name: editName.trim(),
        description: editDescription.trim(),
        icon: editIcon.trim() || null,
        mcVersion: editMcVersion.trim(),
        modLoader: editLoader,
        loaderVersion: editLoader === "vanilla" ? null : editLoaderVersion || null,
        javaPath: editJava.trim() || null,
        minMemoryMb: parseOptionalInt(editMinMem),
        maxMemoryMb: parseOptionalInt(editMaxMem),
        jvmArgs: editJvmArgs.trim() || null,
        customWidth: parseOptionalInt(editWidth),
        customHeight: parseOptionalInt(editHeight),
      });
      await onRefreshInstances();
      setStatusMsg(`Saved settings for "${updated.name}"`);
    } catch (err) {
      onError((err as { message: string }).message);
    } finally {
      setBusy(false);
    }
  }

  // Clear modpack status whenever a different instance is selected, and ignore
  // any in-flight check that was started for the previous instance.
  useEffect(() => {
    packRequestRef.current += 1;
    setPackStatus(null);
    setPackChecked(false);
    setPackChecking(false);
    setPackError(null);
    setPackCheckedAt(null);
    setVersionFilter("");
    setExpandedChangelog(null);
    setPendingSwitch(null);
    setSwitchError(null);
  }, [selected?.id]);

  const runCheckModpack = useCallback(async () => {
    if (!selected) return;
    const requestId = ++packRequestRef.current;
    setPackChecking(true);
    setPackError(null);
    try {
      const status = await launcherApi.checkModpackUpdates(selected.id);
      if (requestId !== packRequestRef.current) return;
      setPackStatus(status);
      setPackCheckedAt(
        new Date().toLocaleTimeString([], {
          hour: "2-digit",
          minute: "2-digit",
        })
      );
    } catch (err) {
      if (requestId !== packRequestRef.current) return;
      setPackError((err as { message: string }).message);
    } finally {
      if (requestId === packRequestRef.current) {
        setPackChecked(true);
        setPackChecking(false);
      }
    }
  }, [selected]);

  // Automatically check the modpack project when a tracked instance is selected,
  // so the Updates badge and banner report newer versions without extra clicks.
  useEffect(() => {
    if (
      !selected ||
      !selected.modpackSource ||
      !selected.modpackProjectId ||
      packChecked ||
      packChecking
    ) {
      return;
    }
    void runCheckModpack();
  }, [selected, packChecked, packChecking, runCheckModpack]);

  // Bring the inline switch confirmation (and its buttons) into view when opened.
  useEffect(() => {
    if (!pendingSwitch) return;
    switchConfirmRef.current?.scrollIntoView({
      block: "nearest",
      behavior: "smooth",
    });
  }, [pendingSwitch]);

  async function handleSwitchVersion(version: ModpackVersion) {
    if (!selected || switching) return;
    setSwitching(true);
    setPendingSwitch(null);
    setSwitchError(null);
    try {
      const res = await launcherApi.switchModpackVersion(
        selected.id,
        version.versionId
      );
      await onRefreshInstances();
      await loadSelectedDetails();
      await runCheckModpack();
      setStatusMsg(
        `Switched "${res.instance.name}" to modpack version ${version.versionNumber} (${res.instance.mcVersion} · ${res.instance.modLoader}${
          res.instance.loaderVersion ? ` ${res.instance.loaderVersion}` : ""
        }) — ${res.downloadedFiles} file${res.downloadedFiles === 1 ? "" : "s"}, ${
          res.extractedOverrides
        } override${res.extractedOverrides === 1 ? "" : "s"}${
          res.externalManualFiles.length > 0
            ? `. Manual download still needed for: ${res.externalManualFiles.join(", ")}`
            : ""
        }`
      );
    } catch (err) {
      setSwitchError((err as { message: string }).message);
    } finally {
      setSwitching(false);
    }
  }

  const selectedRunning = selected
    ? runningGames.find(
        (p) =>
          runInstances[p.runId] === selected.id && p.status.state === "running"
      )
    : undefined;
  const selectedLaunching =
    launching && !!selected && launchingInstanceId === selected.id;
  const downloadPct =
    downloadProgress && downloadProgress.totalFiles > 0
      ? Math.min(
          100,
          Math.round(
            (downloadProgress.completedFiles / downloadProgress.totalFiles) *
              100
          )
        )
      : 0;

  // Modpack version manager helpers (Updates tab).
  const packTracked = Boolean(
    selected?.modpackSource && selected?.modpackProjectId
  );
  const packVersions = packStatus?.versions ?? [];
  const currentVersionIdx = packStatus?.currentVersionId
    ? packVersions.findIndex((v) => v.versionId === packStatus.currentVersionId)
    : -1;
  const filterQuery = versionFilter.trim().toLowerCase();
  const filteredVersions = filterQuery
    ? packVersions.filter(
        (v) =>
          v.versionNumber.toLowerCase().includes(filterQuery) ||
          v.name.toLowerCase().includes(filterQuery) ||
          (v.versionType ?? "").toLowerCase().includes(filterQuery) ||
          v.gameVersions.some((g) => g.toLowerCase().includes(filterQuery))
      )
    : packVersions;
  const latestAvailable = packStatus?.latestVersionId
    ? packVersions.find((v) => v.versionId === packStatus.latestVersionId) ??
      null
    : null;
  const switchBlocked =
    switching || Boolean(selectedRunning) || selectedLaunching;

  return (
    <div className="flex h-full flex-col gap-6 p-6 md:p-8">
      <header className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-semibold tracking-tight text-zinc-900 dark:text-white">
            Instances
          </h1>
          <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
            Completely isolated Minecraft installations with per-instance mods, configs, and loaders
          </p>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => setShowImport((v) => !v)}
            className="inline-flex items-center gap-2 rounded-xl border border-zinc-200/80 px-4 py-2 text-xs font-medium hover:border-accent/50 dark:border-white/[0.08]"
          >
            <Upload className="h-3.5 w-3.5" />
            Import Archive
          </button>
          <button
            type="button"
            onClick={() => setShowCreate((v) => !v)}
            className="inline-flex items-center gap-2 rounded-xl bg-accent px-4 py-2 text-xs font-semibold text-white hover:brightness-110"
          >
            <Plus className="h-3.5 w-3.5" />
            New Instance
          </button>
        </div>
      </header>

      {showImport && (
        <form
          onSubmit={handleImport}
          className="grid grid-cols-1 gap-3 rounded-2xl border border-accent/30 bg-surface-1 p-5 md:grid-cols-3"
        >
          <input
            type="text"
            required
            placeholder="Path to exported instance .zip"
            value={importZipPath}
            onChange={(e) => setImportZipPath(e.target.value)}
            className={`${INPUT} font-mono md:col-span-2`}
          />
          <input
            type="text"
            placeholder="Optional new name"
            value={importName}
            onChange={(e) => setImportName(e.target.value)}
            className={INPUT}
          />
          <div className="flex gap-2 md:col-span-3">
            <button
              type="submit"
              disabled={busy}
              className="inline-flex items-center gap-1.5 rounded-xl bg-accent px-4 py-2 text-xs font-semibold text-white disabled:opacity-50"
            >
              <Upload className="h-3.5 w-3.5" />
              {busy ? "Importing..." : "Import Instance"}
            </button>
            <button
              type="button"
              onClick={() => setShowImport(false)}
              className="inline-flex items-center gap-1.5 rounded-xl border border-zinc-200/80 px-4 py-2 text-xs dark:border-white/[0.08]"
            >
              <X className="h-3.5 w-3.5" />
              Cancel
            </button>
          </div>
        </form>
      )}

      {showCreate && (
        <form
          onSubmit={handleCreate}
          className="grid grid-cols-1 gap-4 rounded-2xl border border-accent/30 bg-surface-1 p-5 md:grid-cols-4"
        >
          <input
            type="text"
            required
            placeholder="Instance name (e.g. Survival 1.21)"
            value={name}
            onChange={(e) => setName(e.target.value)}
            className={INPUT}
          />
          <input
            type="text"
            required
            placeholder="MC Version (e.g. 1.21.4)"
            value={mcVersion}
            onChange={(e) => setMcVersion(e.target.value)}
            className={INPUT}
          />
          <select
            value={loader}
            onChange={(e) => setLoader(e.target.value as ModLoader)}
            className={`${INPUT} capitalize`}
          >
            {LOADERS.map((l) => (
              <option key={l} value={l}>
                {l}
              </option>
            ))}
          </select>
          <select
            disabled={loader === "vanilla"}
            value={loaderVersion}
            onChange={(e) => setLoaderVersion(e.target.value)}
            className={`${INPUT} disabled:opacity-50`}
          >
            {loader === "vanilla" ? (
              <option value="">No loader</option>
            ) : loaderVersions.length === 0 ? (
              <option value="">Latest compatible</option>
            ) : (
              loaderVersions.slice(0, 30).map((lv) => (
                <option key={lv.version} value={lv.version}>
                  {lv.version} {lv.stable ? "(stable)" : ""}
                </option>
              ))
            )}
          </select>
          <input
            type="text"
            placeholder="Optional description"
            value={description}
            onChange={(e) => setDescription(e.target.value)}
            className={`${INPUT} md:col-span-3`}
          />
          <button
            type="submit"
            className="inline-flex items-center gap-1.5 rounded-xl bg-accent px-4 py-2 text-xs font-semibold text-white"
          >
            <Plus className="h-3.5 w-3.5" />
            Create Instance
          </button>
        </form>
      )}

      {statusMsg && (
        <div className="flex items-center gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-4 py-2.5 text-xs text-emerald-700 dark:text-emerald-300">
          <CheckCircle2 className="h-4 w-4 shrink-0" />
          <span className="min-w-0 break-words">{statusMsg}</span>
        </div>
      )}

      <div className="grid flex-1 grid-cols-1 gap-5 lg:grid-cols-3">
        {/* Left List */}
        <div className="space-y-2.5">
          <div className="flex items-center justify-between px-1 text-xs font-medium text-zinc-500 dark:text-zinc-400">
            <span>Your Instances</span>
            <span>{instances.length}</span>
          </div>
          {instances.length === 0 ? (
            <div className="rounded-2xl border border-dashed border-zinc-300/70 p-6 text-center text-xs text-zinc-500 dark:border-white/[0.08]">
              <p className="font-medium text-zinc-700 dark:text-zinc-300">
                No instances yet
              </p>
              <p className="mt-1">
                Create an isolated instance, or install a modpack to get a
                ready-made setup.
              </p>
              <div className="mt-3 flex flex-wrap justify-center gap-2">
                <button
                  type="button"
                  onClick={() => setShowCreate(true)}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 font-semibold text-white"
                >
                  <Plus className="h-3.5 w-3.5" />
                  New Instance
                </button>
                <button
                  type="button"
                  onClick={() => onNavigate("modpacks")}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200/80 px-3 py-1.5 font-medium dark:border-white/[0.08]"
                >
                  <FolderArchive className="h-3.5 w-3.5" />
                  Browse Modpacks
                </button>
              </div>
            </div>
          ) : (
            instances.map((inst) => {
              const itemRunning = runningGames.find(
                (p) =>
                  runInstances[p.runId] === inst.id &&
                  p.status.state === "running"
              );
              const itemLaunching =
                launching && launchingInstanceId === inst.id;
              return (
                <button
                  key={inst.id}
                  type="button"
                  onClick={() => {
                    setSelectedId(inst.id);
                    setStatusMsg(null);
                  }}
                  className={`flex w-full items-center gap-3 rounded-2xl border p-4 text-left transition ${
                    selected?.id === inst.id
                      ? "border-accent bg-accent/10"
                      : "border-zinc-200/80 bg-surface-1 hover:border-accent/40 dark:border-white/[0.06]"
                  }`}
                >
                  <span className="relative flex h-10 w-10 shrink-0 items-center justify-center">
                    <InstanceAvatar icon={inst.icon} name={inst.name} />
                    {itemRunning && (
                      <span
                        title="Running"
                        className="absolute -right-0.5 -top-0.5 h-2.5 w-2.5 rounded-full bg-emerald-400 ring-2 ring-surface-1"
                      />
                    )}
                    {itemLaunching && (
                      <span
                        title="Launching"
                        className="absolute -right-1 -top-1 flex h-4 w-4 items-center justify-center rounded-full bg-surface-1 text-accent"
                      >
                        <Loader2 className="h-3 w-3 animate-spin" />
                      </span>
                    )}
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                      {inst.name}
                    </span>
                    <span className="mt-1 flex flex-wrap items-center gap-1.5 text-xs text-zinc-500 dark:text-zinc-400">
                      <span className="truncate">
                        {inst.mcVersion} · {inst.modLoader}
                        {inst.lastPlayedAt
                          ? ` · ${new Date(inst.lastPlayedAt).toLocaleDateString()}`
                          : ""}
                      </span>
                      {itemRunning && (
                        <span className="inline-flex items-center gap-1 rounded-md bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-700 dark:text-emerald-300">
                          <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-emerald-400" />
                          Running
                        </span>
                      )}
                      {itemLaunching && (
                        <span className="inline-flex items-center gap-1 rounded-md bg-accent/15 px-1.5 py-0.5 text-[10px] font-semibold text-accent">
                          <Loader2 className="h-2.5 w-2.5 animate-spin" />
                          Launching
                        </span>
                      )}
                    </span>
                  </span>
                </button>
              );
            })
          )}
        </div>

        {/* Detail Pane */}
        {selected && (
          <div className="flex flex-col gap-4 rounded-2xl border border-zinc-200/80 bg-surface-1 p-5 dark:border-white/[0.06] lg:col-span-2">
            <div className="flex flex-wrap items-center justify-between gap-3 border-b border-zinc-200/70 pb-4 dark:border-white/[0.06]">
              <div className="flex min-w-0 items-center gap-3">
                <InstanceAvatar icon={selected.icon} name={selected.name} size="lg" />
                <div className="min-w-0">
                <h2 className="truncate text-lg font-semibold text-zinc-900 dark:text-white">
                  {selected.name}
                </h2>
                <p className="text-xs text-zinc-500 dark:text-zinc-400">
                  {selected.mcVersion} · {selected.modLoader}
                  {selected.loaderVersion ? ` (${selected.loaderVersion})` : ""}
                  {selected.description ? ` · ${selected.description}` : ""}
                </p>
                {(selectedRunning || selectedLaunching) && (
                  <div className="mt-2 flex flex-wrap items-center gap-2 text-[11px]">
                    {selectedRunning && (
                      <span className="inline-flex items-center gap-1.5 rounded-full bg-emerald-500/15 px-2.5 py-0.5 font-semibold text-emerald-700 dark:text-emerald-300">
                        <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-emerald-400" />
                        Running
                        {selectedRunning.pid ? ` · PID ${selectedRunning.pid}` : ""}
                      </span>
                    )}
                    {selectedLaunching && (
                      <span className="inline-flex items-center gap-1.5 rounded-full bg-accent/15 px-2.5 py-0.5 font-semibold text-accent">
                        <Loader2 className="h-3 w-3 animate-spin" />
                        Launching…
                      </span>
                    )}
                    {selectedRunning && (
                      <button
                        type="button"
                        onClick={() => onNavigate("home")}
                        className="text-zinc-500 hover:text-accent dark:text-zinc-400"
                      >
                        View session logs →
                      </button>
                    )}
                  </div>
                )}
                </div>
              </div>

              <div className="flex flex-wrap items-center gap-2">
                {selectedRunning ? (
                  <button
                    type="button"
                    onClick={() => onStopGame(selectedRunning.runId)}
                    title={`Stop ${selected.name}`}
                    className="inline-flex items-center gap-1.5 rounded-xl bg-rose-600 px-4 py-2 text-xs font-semibold text-white transition hover:bg-rose-500"
                  >
                    <Square className="h-3.5 w-3.5 fill-current" />
                    Stop
                  </button>
                ) : (
                  <button
                    type="button"
                    disabled={launching}
                    aria-busy={selectedLaunching}
                    title={
                      launching && !selectedLaunching
                        ? "Another launch is already in progress"
                        : undefined
                    }
                    onClick={() => onLaunchInstance(selected.id)}
                    className="inline-flex items-center gap-1.5 rounded-xl bg-accent px-4 py-2 text-xs font-semibold text-white transition hover:brightness-110 disabled:cursor-wait disabled:opacity-60"
                  >
                    {selectedLaunching ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <Play className="h-3.5 w-3.5 fill-current" />
                    )}
                    {selectedLaunching ? "Launching..." : "Launch"}
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => {
                    void launcherApi
                      .openInstanceDirectory(selected.id)
                      .catch((err: { message?: string }) =>
                        onError(err.message ?? "Failed to open instance folder")
                      );
                  }}
                  className="inline-flex items-center gap-1.5 rounded-xl border border-zinc-200/80 px-3 py-2 text-xs dark:border-white/[0.08]"
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                  Folder
                </button>
                <button
                  type="button"
                  disabled={busy}
                  onClick={async () => {
                    setBusy(true);
                    try {
                      const clone = await launcherApi.duplicateInstance(
                        selected.id
                      );
                      await onRefreshInstances();
                      setSelectedId(clone.id);
                      setStatusMsg(`Duplicated as "${clone.name}"`);
                    } catch (err) {
                      onError((err as { message: string }).message);
                    } finally {
                      setBusy(false);
                    }
                  }}
                  className="inline-flex items-center gap-1.5 rounded-xl border border-zinc-200/80 px-3 py-2 text-xs disabled:opacity-50 dark:border-white/[0.08]"
                >
                  <Copy className="h-3.5 w-3.5" />
                  Duplicate
                </button>
                {confirmDeleteId === selected.id ? (
                  <button
                    type="button"
                    onClick={async () => {
                      try {
                        await launcherApi.deleteInstance(selected.id);
                        setConfirmDeleteId(null);
                        setSelectedId(null);
                        await onRefreshInstances();
                      } catch (err) {
                        onError((err as { message: string }).message);
                      }
                    }}
                    className="inline-flex items-center gap-1.5 rounded-xl bg-rose-600 px-3 py-2 text-xs font-semibold text-white"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                    Confirm Delete
                  </button>
                ) : (
                  <button
                    type="button"
                    title="Delete instance"
                    onClick={() => setConfirmDeleteId(selected.id)}
                    className="rounded-xl border border-rose-500/30 px-3 py-2 text-xs text-rose-400"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                )}
              </div>
            </div>

            {/* Inline launch progress while this instance is being prepared */}
            {selectedLaunching && (
              <div className="rounded-xl border border-accent/25 bg-accent/5 px-3.5 py-3 text-xs">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="flex min-w-0 items-center gap-2">
                    <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin text-accent" />
                    <span className="truncate font-medium text-zinc-900 dark:text-zinc-100">
                      {downloadProgress
                        ? `${downloadProgress.operation}${
                            downloadProgress.currentFile
                              ? ` · ${downloadProgress.currentFile}`
                              : ""
                          }`
                        : "Checking version files, Java runtime and libraries…"}
                    </span>
                  </div>
                  <div className="flex items-center gap-3">
                    {downloadProgress && downloadProgress.totalFiles > 0 && (
                      <span className="font-mono text-zinc-600 dark:text-zinc-300">
                        {downloadProgress.completedFiles}/
                        {downloadProgress.totalFiles} ({downloadPct}%)
                      </span>
                    )}
                    {downloadProgress && (
                      <button
                        type="button"
                        onClick={onCancelDownload}
                        className="inline-flex items-center gap-1 rounded-lg border border-rose-500/30 bg-rose-500/10 px-2 py-0.5 text-[11px] font-medium text-rose-700 hover:bg-rose-500/20 dark:text-rose-300"
                      >
                        <X className="h-3 w-3" />
                        Cancel
                      </button>
                    )}
                  </div>
                </div>
                <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-zinc-200 dark:bg-white/[0.08]">
                  <div
                    className={`h-full rounded-full bg-accent transition-all duration-150 ${
                      downloadProgress ? "" : "w-1/3 animate-pulse"
                    }`}
                    style={
                      downloadProgress ? { width: `${downloadPct}%` } : undefined
                    }
                  />
                </div>
              </div>
            )}

            {/* Sub-tabs */}
            <div
              role="tablist"
              aria-label="Instance sections"
              className="flex w-fit max-w-full flex-wrap items-center gap-1 rounded-xl bg-zinc-100/80 p-1 dark:bg-white/[0.03]"
            >
              {TABS.map((t) => {
                const active = tab === t.id;
                return (
                  <button
                    key={t.id}
                    type="button"
                    role="tab"
                    aria-selected={active}
                    onClick={() => setTab(t.id)}
                    className={`inline-flex items-center gap-1.5 rounded-lg px-3.5 py-1.5 text-xs font-medium transition ${
                      active
                        ? "bg-surface-1 text-accent shadow-sm ring-1 ring-accent/20"
                        : "text-zinc-500 hover:text-zinc-900 dark:text-zinc-400 dark:hover:text-zinc-100"
                    }`}
                  >
                    <t.icon className="h-3.5 w-3.5" />
                    {t.label}
                    {t.id === "mods" && (
                      <span className="rounded-md bg-zinc-500/10 px-1.5 py-0.5 text-[10px] text-zinc-500 dark:text-zinc-400">
                        {installedMods.length}
                      </span>
                    )}
                    {t.id === "updates" &&
                      (packChecking ? (
                        <Loader2 className="h-3 w-3 animate-spin text-accent" />
                      ) : packStatus?.updateAvailable ? (
                        <span className="rounded-md bg-accent px-1.5 py-0.5 text-[10px] font-semibold text-white">
                          Update
                        </span>
                      ) : switching ? (
                        <Loader2 className="h-3 w-3 animate-spin text-accent" />
                      ) : null)}
                  </button>
                );
              })}
            </div>

            {tab === "mods" && (
              <div className="space-y-3 text-xs">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="text-zinc-500">
                    {installedMods.length} mod JARs installed · drop .jar files here to import
                  </span>
                  <div className="flex flex-wrap items-center gap-2">
                    <button
                      type="button"
                      onClick={() => setTab("content")}
                      className="inline-flex items-center gap-1.5 rounded-lg bg-accent/15 px-2.5 py-1.5 font-semibold text-accent transition hover:bg-accent/25"
                    >
                      <Plus className="h-3 w-3" />
                      Add Content
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        void launcherApi
                          .openInstanceDirectory(selected.id, "mods")
                          .catch((err: { message?: string }) =>
                            onError(err.message ?? "Failed to open mods folder")
                          )
                      }
                      className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200/80 px-2.5 py-1.5 dark:border-white/[0.08]"
                    >
                      <FolderOpen className="h-3 w-3" />
                      Open mods/
                    </button>
                  </div>
                </div>

                {packStatus?.updateAvailable &&
                  packStatus.latestVersionNumber && (
                    <button
                      type="button"
                      onClick={() => setTab("updates")}
                      className="flex w-full items-center justify-between gap-2 rounded-xl border border-accent/30 bg-accent/5 px-3.5 py-2.5 text-left transition hover:bg-accent/10"
                    >
                      <span className="flex items-center gap-2 font-medium text-zinc-900 dark:text-zinc-100">
                        <Sparkles className="h-3.5 w-3.5 text-accent" />
                        Modpack update available
                        {packStatus.projectTitle
                          ? `: ${packStatus.projectTitle}`
                          : ""}{" "}
                        {packStatus.latestVersionNumber}
                      </span>
                      <span className="inline-flex shrink-0 items-center gap-1 font-semibold text-accent">
                        Review in Updates
                        <ChevronRight className="h-3 w-3" />
                      </span>
                    </button>
                  )}

                {installedMods.length === 0 ? (
                  <div className="rounded-xl border border-dashed border-zinc-300/70 p-4 text-center text-zinc-500 dark:border-white/[0.08]">
                    <p>No mods installed in this instance yet.</p>
                    <p className="mt-1 text-[11px]">
                      Open the <span className="font-medium">Add Content</span>{" "}
                      tab to search and install mods, or import a local .jar
                      below / drag &amp; drop JAR files anywhere on this page.
                    </p>
                  </div>
                ) : (
                  <div className="max-h-64 space-y-2 overflow-y-auto">
                    {installedMods.map((m) => (
                      <div
                        key={m.fileName}
                        className={`flex items-center justify-between gap-2 rounded-xl border border-zinc-200/70 bg-surface-0/50 px-3 py-2 dark:border-white/[0.06] ${
                          m.enabled ? "" : "opacity-60"
                        }`}
                      >
                        <div className="flex min-w-0 items-center gap-2.5">
                          <ModIcon src={modIcons[m.fileName]} name={m.name} size="md" />
                          <div className="min-w-0">
                            <div className="truncate font-semibold text-zinc-900 dark:text-zinc-100">
                              {m.name}
                            </div>
                            <div className="truncate font-mono text-[11px] text-zinc-500">
                              {m.fileName} · {formatBytes(m.sizeBytes)}
                              {m.authors.length > 0 ? ` · ${m.authors.join(", ")}` : ""}
                            </div>
                          </div>
                        </div>
                        <div className="flex shrink-0 items-center gap-2">
                          <label className="flex items-center gap-1 text-[11px] text-zinc-500">
                            <input
                              type="checkbox"
                              checked={m.enabled}
                              onChange={async (e) => {
                                const nextEnabled = e.target.checked;
                                // Flip the checkbox immediately; refetch silently after.
                                const optimisticEntry = rememberInstanceMods(
                                  selected.id,
                                  installedMods.map((x) =>
                                    x.fileName === m.fileName
                                      ? { ...x, enabled: nextEnabled }
                                      : x
                                  )
                                );
                                setDetailsById((prev) => ({
                                  ...prev,
                                  [selected.id]: optimisticEntry,
                                }));
                                try {
                                  await launcherApi.toggleMod(
                                    selected.id,
                                    m.fileName,
                                    nextEnabled
                                  );
                                  await loadSelectedDetails();
                                } catch (err) {
                                  onError((err as { message: string }).message);
                                  await loadSelectedDetails();
                                }
                              }}
                              className="h-4 w-4 accent-accent"
                            />
                            {m.enabled ? "On" : "Off"}
                          </label>
                          {confirmMod === m.fileName ? (
                            <button
                              type="button"
                              onClick={async () => {
                                try {
                                  await launcherApi.removeMod(
                                    selected.id,
                                    m.fileName
                                  );
                                  setConfirmMod(null);
                                  // Drop the row immediately; the refetch below
                                  // only heals anything else that changed.
                                  const optimisticEntry = rememberInstanceMods(
                                    selected.id,
                                    installedMods.filter(
                                      (x) => x.fileName !== m.fileName
                                    )
                                  );
                                  setDetailsById((prev) => ({
                                    ...prev,
                                    [selected.id]: optimisticEntry,
                                  }));
                                  await loadSelectedDetails();
                                } catch (err) {
                                  onError((err as { message: string }).message);
                                }
                              }}
                              className="inline-flex items-center gap-1 rounded-md bg-rose-600 px-2 py-1 text-[10px] font-semibold text-white"
                            >
                              <Check className="h-3 w-3" />
                              Confirm
                            </button>
                          ) : (
                            <button
                              type="button"
                              title="Remove mod"
                              onClick={() => setConfirmMod(m.fileName)}
                              className="text-zinc-400 hover:text-rose-400"
                            >
                              <Trash2 className="h-3.5 w-3.5" />
                            </button>
                          )}
                        </div>
                      </div>
                    ))}
                  </div>
                )}

                <div className="flex flex-wrap gap-2">
                  <input
                    type="text"
                    value={localModPath}
                    onChange={(e) => setLocalModPath(e.target.value)}
                    placeholder="Path to local .jar mod to import..."
                    className={`${INPUT} min-w-[200px] flex-1 font-mono`}
                  />
                  <button
                    type="button"
                    disabled={busy || !localModPath.trim()}
                    onClick={async () => {
                      if (!selected || !localModPath.trim()) return;
                      setBusy(true);
                      try {
                        const info = await launcherApi.importLocalMod(
                          selected.id,
                          localModPath.trim()
                        );
                        setLocalModPath("");
                        setStatusMsg(`Imported ${info.name}`);
                        await loadSelectedDetails();
                      } catch (err) {
                        onError((err as { message: string }).message);
                      } finally {
                        setBusy(false);
                      }
                    }}
                    className="inline-flex items-center gap-1.5 rounded-xl bg-accent px-3 py-2 font-semibold text-white disabled:opacity-50"
                  >
                    <Upload className="h-3.5 w-3.5" />
                    Import JAR
                  </button>
                </div>
              </div>
            )}

            {tab === "content" && (
              <InstanceContentBrowser
                instance={selected}
                installedMods={installedMods}
                onInstalled={loadSelectedDetails}
                onError={onError}
              />
            )}

            {tab === "updates" && (
              <div className="space-y-3 text-xs">
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="min-w-0">
                    <h3 className="inline-flex items-center gap-1.5 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                      <Package className="h-4 w-4 text-accent" />
                      Modpack Version
                    </h3>
                    <p className="mt-0.5 max-w-xl text-[11px] leading-relaxed text-zinc-500 dark:text-zinc-400">
                      Checks the modpack project this instance was installed
                      from for newer versions, and lets you upgrade or downgrade
                      the pack in place. Individual mod JARs aren&apos;t checked
                      separately — they follow the modpack version.
                    </p>
                  </div>
                  {packTracked && (
                    <button
                      type="button"
                      disabled={packChecking || switching}
                      onClick={() => void runCheckModpack()}
                      className="inline-flex shrink-0 items-center gap-1.5 rounded-lg border border-zinc-200/80 px-3 py-1.5 font-medium disabled:opacity-50 dark:border-white/[0.08]"
                    >
                      <RefreshCw
                        className={`h-3 w-3 ${packChecking ? "animate-spin" : ""}`}
                      />
                      {packChecking
                        ? "Checking..."
                        : packChecked
                          ? "Check Again"
                          : "Check for Updates"}
                    </button>
                  )}
                </div>

                {!packTracked ? (
                  <div className="rounded-xl border border-dashed border-zinc-300/70 p-4 text-zinc-600 dark:border-white/[0.08] dark:text-zinc-300">
                    <div className="font-semibold text-zinc-900 dark:text-zinc-100">
                      This instance isn&apos;t managed by a modpack
                    </div>
                    <p className="mt-1 max-w-2xl text-[11px] leading-relaxed">
                      It was created manually or imported without modpack
                      metadata, so there is no modpack project to check for
                      newer versions. Install the pack from the Modpacks tab to
                      get version management — instances created before
                      version tracking are not linked automatically.
                    </p>
                  </div>
                ) : (
                  <>
                    {packChecking && !packStatus && !packError && (
                      <div className="flex items-center gap-2.5 rounded-xl border border-zinc-200/70 bg-surface-0/50 px-3.5 py-3 text-zinc-600 dark:border-white/[0.06] dark:text-zinc-300">
                        <Loader2 className="h-4 w-4 shrink-0 animate-spin text-accent" />
                        Checking the modpack project for newer versions…
                      </div>
                    )}

                    {packError && !packChecking && (
                      <div className="rounded-xl border border-rose-500/30 bg-rose-500/10 px-3.5 py-3 text-rose-700 dark:text-rose-300">
                        <div className="font-semibold">
                          Couldn&apos;t check the modpack for updates
                        </div>
                        <div className="mt-1 break-words">{packError}</div>
                        <div className="mt-1.5 text-[11px] text-zinc-600 dark:text-zinc-300">
                          Check your internet connection (CurseForge packs also
                          need an API key in Settings), then press{" "}
                          <span className="font-medium">Check Again</span>.
                        </div>
                      </div>
                    )}

                    {switchError && !switching && (
                      <div className="rounded-xl border border-rose-500/30 bg-rose-500/10 px-3.5 py-3 text-rose-700 dark:text-rose-300">
                        <div className="font-semibold">
                          Couldn&apos;t change the modpack version
                        </div>
                        <div className="mt-1 break-words">{switchError}</div>
                        <div className="mt-1.5 text-[11px] text-zinc-600 dark:text-zinc-300">
                          Your current version was left untouched. You can try
                          again or pick a different version below.
                        </div>
                      </div>
                    )}

                    {switching && (
                      <div className="rounded-xl border border-accent/25 bg-accent/5 px-3.5 py-3">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <div className="flex min-w-0 items-center gap-2">
                            <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin text-accent" />
                            <span className="truncate font-medium text-zinc-900 dark:text-zinc-100">
                              {downloadProgress
                                ? `${downloadProgress.operation}${
                                    downloadProgress.currentFile
                                      ? ` · ${downloadProgress.currentFile}`
                                      : ""
                                  }`
                                : "Preparing modpack version switch…"}
                            </span>
                          </div>
                          <div className="flex items-center gap-3">
                            {downloadProgress &&
                              downloadProgress.totalFiles > 0 && (
                                <span className="font-mono text-zinc-600 dark:text-zinc-300">
                                  {downloadProgress.completedFiles}/
                                  {downloadProgress.totalFiles} ({downloadPct}%)
                                </span>
                              )}
                            {downloadProgress && (
                              <button
                                type="button"
                                onClick={onCancelDownload}
                                className="inline-flex items-center gap-1 rounded-lg border border-rose-500/30 bg-rose-500/10 px-2 py-0.5 text-[11px] font-medium text-rose-700 hover:bg-rose-500/20 dark:text-rose-300"
                              >
                                <X className="h-3 w-3" />
                                Cancel
                              </button>
                            )}
                          </div>
                        </div>
                        <div className="mt-2 h-1.5 w-full overflow-hidden rounded-full bg-zinc-200 dark:bg-white/[0.08]">
                          <div
                            className={`h-full rounded-full bg-accent transition-all duration-150 ${
                              downloadProgress ? "" : "w-1/3 animate-pulse"
                            }`}
                            style={
                              downloadProgress
                                ? { width: `${downloadPct}%` }
                                : undefined
                            }
                          />
                        </div>
                        <p className="mt-2 text-[11px] text-zinc-500 dark:text-zinc-400">
                          Downloading the selected modpack version and replacing
                          pack-managed files. Saves, screenshots, resource and
                          shader packs, logs, and extra mods you added are kept.
                        </p>
                      </div>
                    )}

                    {packStatus && !packStatus.linked && !packChecking && (
                      <div className="rounded-xl border border-zinc-200/70 bg-surface-0/50 px-3.5 py-3 text-zinc-600 dark:border-white/[0.06] dark:text-zinc-300">
                        This instance isn&apos;t linked to a modpack project, so
                        its version cannot be checked or changed.
                      </div>
                    )}

                    {packStatus?.linked && !packChecking && !switching && (
                      <>
                        {packStatus.updateAvailable && latestAvailable && (
                          <div className="rounded-xl border border-accent/30 bg-accent/5 px-3.5 py-3">
                            <div className="flex flex-wrap items-start justify-between gap-3">
                              <div className="flex min-w-0 items-start gap-2.5">
                                <Sparkles className="mt-0.5 h-4 w-4 shrink-0 text-accent" />
                                <div className="min-w-0">
                                  <div className="font-semibold text-zinc-900 dark:text-zinc-100">
                                    Update available:{" "}
                                    {packStatus.projectTitle ?? "Modpack"}{" "}
                                    {latestAvailable.versionNumber}
                                  </div>
                                  <div className="mt-0.5 text-zinc-600 dark:text-zinc-300">
                                    You&apos;re on version{" "}
                                    {packStatus.currentVersionNumber ??
                                      "unknown"}
                                    .{" "}
                                    {packStatus.projectTitle
                                      ? `${packStatus.projectTitle} `
                                      : "The modpack "}
                                    {latestAvailable.versionNumber} is newer
                                    {latestAvailable.published
                                      ? ` (published ${formatPackDate(latestAvailable.published)})`
                                      : ""}
                                    . Upgrading replaces the pack&apos;s mods
                                    and configs; your worlds and personal files
                                    stay.
                                  </div>
                                </div>
                              </div>
                              <button
                                type="button"
                                disabled={switchBlocked}
                                onClick={() => {
                                  setSwitchError(null);
                                  setPendingSwitch(latestAvailable);
                                }}
                                className="inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 text-[11px] font-semibold text-white disabled:cursor-not-allowed disabled:opacity-50"
                              >
                                <Download className="h-3 w-3" />
                                Upgrade to {latestAvailable.versionNumber}
                              </button>
                            </div>
                            {(selectedRunning || selectedLaunching) && (
                              <p className="mt-2 text-[11px] text-zinc-600 dark:text-zinc-300">
                                Stop the running game before changing the
                                modpack version.
                              </p>
                            )}
                          </div>
                        )}

                        {!packStatus.updateAvailable && (
                          <div
                            className={`flex items-start gap-3 rounded-xl px-3.5 py-3 ${
                              packStatus.currentVersionFound
                                ? "border border-emerald-500/30 bg-emerald-500/10"
                                : "border border-amber-500/30 bg-amber-500/10"
                            }`}
                          >
                            {packStatus.currentVersionFound ? (
                              <CheckCircle2 className="mt-0.5 h-4 w-4 shrink-0 text-emerald-600 dark:text-emerald-400" />
                            ) : (
                              <Sparkles className="mt-0.5 h-4 w-4 shrink-0 text-amber-600 dark:text-amber-400" />
                            )}
                            <div>
                              <div
                                className={`font-semibold ${
                                  packStatus.currentVersionFound
                                    ? "text-emerald-700 dark:text-emerald-300"
                                    : "text-amber-700 dark:text-amber-300"
                                }`}
                              >
                                {!packStatus.currentVersionFound
                                  ? "Installed version is no longer listed"
                                  : packStatus.currentVersionId ===
                                      packVersions[0]?.versionId
                                    ? "You're on the latest version"
                                    : "No automatic update available"}
                              </div>
                              <div className="mt-0.5 text-zinc-600 dark:text-zinc-300">
                                {!packStatus.currentVersionFound
                                  ? `Version ${packStatus.currentVersionNumber ?? "you have installed"} isn't in the project's published version list anymore. Pick any listed version below to switch to it.`
                                  : packStatus.currentVersionId ===
                                      packVersions[0]?.versionId
                                    ? `${packStatus.projectTitle ?? "This modpack"} ${packStatus.currentVersionNumber ?? ""} is the newest automatically installable version${
                                        packCheckedAt
                                          ? ` · checked at ${packCheckedAt}`
                                          : ""
                                      }.`
                                    : `You're on ${packStatus.currentVersionNumber ?? "an older version"}. Newer versions exist, but they don't offer an automated download — you can still switch to a version that does from the list below.`}
                              </div>
                            </div>
                          </div>
                        )}
                      </>
                    )}

                    {packStatus?.linked && (
                      <div className="space-y-2">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <span className="text-[11px] font-semibold uppercase tracking-wide text-zinc-500 dark:text-zinc-400">
                            All versions ({filteredVersions.length}
                            {filteredVersions.length !== packVersions.length
                              ? ` of ${packVersions.length}`
                              : ""}
                            )
                          </span>
                          <div className="flex flex-wrap items-center gap-2">
                            <input
                              type="text"
                              value={versionFilter}
                              onChange={(e) => setVersionFilter(e.target.value)}
                              placeholder="Filter versions..."
                              className={`${INPUT} w-44 py-1`}
                            />
                            {packStatus.projectUrl && (
                              <button
                                type="button"
                                onClick={() =>
                                  void openUrl(packStatus.projectUrl!).catch(
                                    () => onError("Unable to open browser")
                                  )
                                }
                                className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200/80 px-2.5 py-1 dark:border-white/[0.08]"
                              >
                                <ExternalLink className="h-3 w-3" />
                                Project page
                              </button>
                            )}
                          </div>
                        </div>

                        {filteredVersions.length === 0 ? (
                          <div className="rounded-xl border border-dashed border-zinc-300/70 p-4 text-center text-zinc-500 dark:border-white/[0.08]">
                            {packVersions.length === 0
                              ? "This modpack project has no published versions."
                              : `No versions match "${versionFilter.trim()}".`}
                          </div>
                        ) : (
                          <div className="max-h-[460px] space-y-2 overflow-y-auto pr-0.5">
                            {filteredVersions.map((ver) => {
                              const originalIdx = packVersions.findIndex(
                                (v) => v.versionId === ver.versionId
                              );
                              const isInstalled =
                                packStatus.currentVersionId === ver.versionId;
                              const isNewer =
                                currentVersionIdx >= 0 &&
                                originalIdx >= 0 &&
                                originalIdx < currentVersionIdx;
                              const isOlder =
                                currentVersionIdx >= 0 &&
                                originalIdx > currentVersionIdx;
                              const downloadable =
                                Boolean(ver.downloadUrl) &&
                                !ver.externalDownloadRequired;
                              const actionLabel = isNewer
                                ? "Upgrade"
                                : isOlder
                                  ? "Downgrade"
                                  : "Switch";
                              const confirming =
                                pendingSwitch?.versionId === ver.versionId;
                              const changelogOpen =
                                expandedChangelog === ver.versionId;
                              const typeColor =
                                ver.versionType === "release"
                                  ? "bg-emerald-500/15 text-emerald-700 dark:text-emerald-300"
                                  : ver.versionType === "beta"
                                    ? "bg-amber-500/15 text-amber-700 dark:text-amber-300"
                                    : ver.versionType === "alpha"
                                      ? "bg-rose-500/15 text-rose-700 dark:text-rose-300"
                                      : "bg-zinc-500/10 text-zinc-500 dark:text-zinc-400";
                              return (
                                <div
                                  key={ver.versionId}
                                  className={`rounded-xl border bg-surface-0/50 p-3 transition ${
                                    isInstalled
                                      ? "border-accent/50 dark:border-accent/40"
                                      : "border-zinc-200/70 dark:border-white/[0.06]"
                                  }`}
                                >
                                  <div className="flex flex-wrap items-start justify-between gap-3">
                                    <div className="min-w-0 flex-1 space-y-1">
                                      <div className="flex flex-wrap items-center gap-1.5">
                                        <span className="font-semibold text-zinc-900 dark:text-zinc-100">
                                          {ver.versionNumber}
                                        </span>
                                        {isInstalled && (
                                          <span className="rounded-md bg-accent px-1.5 py-0.5 text-[10px] font-semibold text-white">
                                            Installed
                                          </span>
                                        )}
                                        {isNewer && (
                                          <span className="rounded-md bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-700 dark:text-emerald-300">
                                            Newer
                                          </span>
                                        )}
                                        {isOlder && (
                                          <span className="rounded-md bg-zinc-500/10 px-1.5 py-0.5 text-[10px] font-semibold text-zinc-500 dark:text-zinc-400">
                                            Older
                                          </span>
                                        )}
                                        {ver.versionType && (
                                          <span
                                            className={`rounded-md px-1.5 py-0.5 text-[10px] font-medium capitalize ${typeColor}`}
                                          >
                                            {ver.versionType}
                                          </span>
                                        )}
                                      </div>
                                      {ver.name &&
                                        ver.name !== ver.versionNumber && (
                                          <div className="truncate text-[11px] text-zinc-600 dark:text-zinc-300">
                                            {ver.name}
                                          </div>
                                        )}
                                      <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px] text-zinc-500 dark:text-zinc-400">
                                        {ver.published && (
                                          <span>
                                            {formatPackDate(ver.published)}
                                          </span>
                                        )}
                                        {ver.gameVersions.length > 0 && (
                                          <span>
                                            · MC{" "}
                                            {ver.gameVersions
                                              .slice(0, 3)
                                              .join(", ")}
                                            {ver.gameVersions.length > 3
                                              ? "…"
                                              : ""}
                                          </span>
                                        )}
                                        {ver.loaders.length > 0 && (
                                          <span>
                                            · {ver.loaders.join(", ")}
                                          </span>
                                        )}
                                        {ver.size > 0 && (
                                          <span>· {formatBytes(ver.size)}</span>
                                        )}
                                      </div>
                                      {ver.changelog && (
                                        <div className="pt-0.5">
                                          <button
                                            type="button"
                                            onClick={() =>
                                              setExpandedChangelog(
                                                changelogOpen
                                                  ? null
                                                  : ver.versionId
                                              )
                                            }
                                            className="inline-flex items-center gap-1 text-[11px] font-medium text-accent hover:underline"
                                          >
                                            {changelogOpen ? (
                                              <ChevronDown className="h-3 w-3" />
                                            ) : (
                                              <ChevronRight className="h-3 w-3" />
                                            )}
                                            {changelogOpen
                                              ? "Hide changelog"
                                              : "Changelog"}
                                          </button>
                                          {changelogOpen && (
                                            <pre className="mt-1.5 max-h-48 overflow-y-auto whitespace-pre-wrap break-words rounded-lg bg-zinc-100/70 p-2.5 font-sans text-[11px] leading-relaxed text-zinc-700 dark:bg-white/[0.04] dark:text-zinc-300">
                                              {ver.changelog}
                                            </pre>
                                          )}
                                        </div>
                                      )}
                                    </div>
                                    <div className="flex shrink-0 flex-col items-end gap-1">
                                      {isInstalled ? (
                                        <span className="inline-flex items-center gap-1.5 rounded-lg border border-accent/30 bg-accent/10 px-3 py-1.5 text-[11px] font-semibold text-accent">
                                          <CheckCircle2 className="h-3 w-3" />
                                          Installed
                                        </span>
                                      ) : downloadable ? (
                                        <button
                                          type="button"
                                          disabled={switchBlocked}
                                          onClick={() => {
                                            setSwitchError(null);
                                            setPendingSwitch(
                                              confirming ? null : ver
                                            );
                                          }}
                                          className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-[11px] font-semibold transition disabled:cursor-not-allowed disabled:opacity-50 ${
                                            isNewer
                                              ? "bg-accent text-white"
                                              : "border border-zinc-200/80 dark:border-white/[0.08]"
                                          }`}
                                        >
                                          <Download className="h-3 w-3" />
                                          {actionLabel}
                                        </button>
                                      ) : (
                                        <button
                                          type="button"
                                          disabled
                                          title="This version has no automated download (CurseForge external/restricted files). Download it from the project page and install it as a new modpack."
                                          className="inline-flex cursor-not-allowed items-center gap-1.5 rounded-lg border border-zinc-200/80 px-3 py-1.5 text-[11px] font-medium text-zinc-500 opacity-60 dark:border-white/[0.08]"
                                        >
                                          Manual download
                                        </button>
                                      )}
                                      {(selectedRunning || selectedLaunching) &&
                                        !isInstalled &&
                                        downloadable &&
                                        confirming && (
                                          <span className="text-[10px] text-rose-500">
                                            Stop the game first
                                          </span>
                                        )}
                                    </div>
                                  </div>

                                  {confirming && (
                                    <div
                                      ref={switchConfirmRef}
                                      className="mt-2.5 rounded-lg border border-accent/30 bg-accent/5 px-3 py-2.5"
                                    >
                                      <div className="font-semibold text-zinc-900 dark:text-zinc-100">
                                        {actionLabel} to {ver.versionNumber}?
                                      </div>
                                      <ul className="mt-1 list-disc space-y-0.5 pl-4 text-[11px] text-zinc-600 dark:text-zinc-300">
                                        <li>
                                          Minecraft{" "}
                                          {selected.mcVersion}
                                          {ver.gameVersions[0] &&
                                          ver.gameVersions[0] !==
                                            selected.mcVersion
                                            ? ` → ${ver.gameVersions[0]}`
                                            : " (unchanged)"}
                                        </li>
                                        <li>
                                          Loader {selected.modLoader}
                                          {selected.loaderVersion
                                            ? ` ${selected.loaderVersion}`
                                            : ""}
                                          {ver.loaders[0] &&
                                          ver.loaders[0] !== selected.modLoader
                                            ? ` → ${ver.loaders[0]}`
                                            : " (unchanged)"}
                                        </li>
                                        <li>
                                          Pack-managed mods and config overrides
                                          are replaced with the{" "}
                                          {ver.versionNumber} files. Pack files
                                          that aren&apos;t in the new version
                                          are removed; saves, screenshots,
                                          resource/shader packs, logs and extra
                                          mods you added are kept.
                                        </li>
                                      </ul>
                                      {(selectedRunning ||
                                        selectedLaunching) && (
                                        <p className="mt-1.5 text-[11px] font-medium text-rose-600 dark:text-rose-300">
                                          Stop the game before changing the
                                          modpack version.
                                        </p>
                                      )}
                                      <div className="mt-2 flex flex-wrap items-center gap-2">
                                        <button
                                          type="button"
                                          disabled={switchBlocked}
                                          onClick={() =>
                                            void handleSwitchVersion(ver)
                                          }
                                          className="inline-flex items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 text-[11px] font-semibold text-white disabled:cursor-not-allowed disabled:opacity-50"
                                        >
                                          <Download className="h-3 w-3" />
                                          Confirm {actionLabel}
                                        </button>
                                        <button
                                          type="button"
                                          disabled={switching}
                                          onClick={() => setPendingSwitch(null)}
                                          className="inline-flex items-center gap-1 rounded-lg border border-zinc-200/80 px-3 py-1.5 text-[11px] font-medium dark:border-white/[0.08]"
                                        >
                                          <X className="h-3 w-3" />
                                          Cancel
                                        </button>
                                      </div>
                                    </div>
                                  )}
                                </div>
                              );
                            })}
                          </div>
                        )}

                        <p className="text-[11px] leading-relaxed text-zinc-500 dark:text-zinc-400">
                          Upgrading or downgrading downloads the selected
                          version&apos;s pack files, replaces overrides, and
                          removes pack-managed files that aren&apos;t part of
                          the new version. Your worlds, screenshots, resource
                          and shader packs, logs, and mods you added yourself
                          are never deleted. Close the game before switching.
                        </p>
                      </div>
                    )}
                  </>
                )}
              </div>
            )}

            {tab === "files" && (
              <div className="space-y-3 text-xs">
                <div className="flex flex-wrap gap-2">
                  {FILE_CATEGORIES.map((cat) => {
                    const CatIcon = FILE_CATEGORY_ICONS[cat];
                    return (
                      <button
                        key={cat}
                        type="button"
                        onClick={() => setFileCategory(cat)}
                        className={`inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 capitalize ${
                          fileCategory === cat
                            ? "border-accent bg-accent/15 text-accent"
                            : "border-zinc-200/80 dark:border-white/[0.08]"
                        }`}
                      >
                        <CatIcon className="h-3.5 w-3.5" />
                        {cat}
                      </button>
                    );
                  })}
                </div>

                <div className="flex gap-2">
                  <input
                    type="text"
                    value={importPath}
                    onChange={(e) => setImportPath(e.target.value)}
                    placeholder="Local file path to import into selected folder (or drag and drop files)..."
                    className={`${INPUT} flex-1`}
                  />
                  <button
                    type="button"
                    disabled={busy || !importPath.trim()}
                    onClick={async () => {
                      if (!selected || !importPath.trim()) return;
                      setBusy(true);
                      try {
                        await launcherApi.importInstanceFile(
                          selected.id,
                          fileCategory,
                          importPath.trim()
                        );
                        setImportPath("");
                        await loadSelectedDetails();
                      } catch (err) {
                        onError((err as { message: string }).message);
                      } finally {
                        setBusy(false);
                      }
                    }}
                    className="inline-flex items-center gap-1.5 rounded-xl bg-accent px-3 py-2 font-semibold text-white disabled:opacity-50"
                  >
                    <Upload className="h-3.5 w-3.5" />
                    Import
                  </button>
                </div>

                <div className="max-h-52 space-y-1.5 overflow-y-auto">
                  {files.length === 0 ? (
                    <div className="rounded-xl border border-dashed border-zinc-300/70 p-4 text-center text-zinc-500 dark:border-white/[0.08]">
                      Empty folder
                    </div>
                  ) : (
                    files.map((f) => (
                      <div
                        key={f.name}
                        className="flex items-center justify-between gap-2 rounded-lg bg-surface-0/60 px-3 py-2"
                      >
                        <span className="min-w-0 truncate font-mono">
                          {f.name}
                          <span className="ml-2 text-[11px] text-zinc-500">
                            {f.isDir ? "folder" : formatBytes(f.sizeBytes)}
                          </span>
                        </span>
                        {!f.isDir &&
                          (confirmFile === f.name ? (
                            <button
                              type="button"
                              onClick={async () => {
                                try {
                                  await launcherApi.deleteInstanceFile(
                                    selected.id,
                                    fileCategory,
                                    f.name
                                  );
                                  setConfirmFile(null);
                                  await loadSelectedDetails();
                                } catch (err) {
                                  onError((err as { message: string }).message);
                                }
                              }}
                              className="inline-flex shrink-0 items-center gap-1 rounded-md bg-rose-600 px-2 py-1 text-[10px] font-semibold text-white"
                            >
                              <Check className="h-3 w-3" />
                              Confirm Delete
                            </button>
                          ) : (
                            <button
                              type="button"
                              title="Delete file"
                              onClick={() => setConfirmFile(f.name)}
                              className="shrink-0 text-zinc-400 hover:text-rose-400"
                            >
                              <Trash2 className="h-3.5 w-3.5" />
                            </button>
                          ))}
                      </div>
                    ))
                  )}
                </div>
              </div>
            )}

            {tab === "settings" && (
              <form onSubmit={handleSaveSettings} className="space-y-4 text-xs">
                <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
                  <label className="space-y-1">
                    <span className="text-zinc-500">Name</span>
                    <input
                      type="text"
                      required
                      value={editName}
                      onChange={(e) => setEditName(e.target.value)}
                      className={`${INPUT} w-full`}
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-zinc-500">
                      Icon (emoji, 1–2 chars, or image URL)
                    </span>
                    <div className="flex items-center gap-2">
                      <input
                        type="text"
                        value={editIcon}
                        maxLength={512}
                        onChange={(e) => setEditIcon(e.target.value)}
                        placeholder="e.g. ⚔ or https://…/logo.png"
                        className={`${INPUT} w-full`}
                      />
                      <span className="flex h-9 w-9 shrink-0 items-center justify-center overflow-hidden rounded-xl bg-accent/10">
                        {isImageIcon(editIcon) ? (
                          <img
                            src={editIcon.trim()}
                            alt=""
                            className="h-full w-full object-cover"
                          />
                        ) : (
                          <span className="text-sm font-bold text-accent">
                            {(editIcon.trim() && editIcon.trim().length <= 2
                              ? editIcon.trim()
                              : editName.slice(0, 1).toUpperCase()) || "?"}
                          </span>
                        )}
                      </span>
                    </div>
                  </label>
                  <label className="space-y-1 md:col-span-2">
                    <span className="text-zinc-500">Description</span>
                    <input
                      type="text"
                      value={editDescription}
                      onChange={(e) => setEditDescription(e.target.value)}
                      className={`${INPUT} w-full`}
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-zinc-500">Minecraft Version</span>
                    <input
                      type="text"
                      required
                      value={editMcVersion}
                      onChange={(e) => setEditMcVersion(e.target.value)}
                      className={`${INPUT} w-full`}
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-zinc-500">Mod Loader</span>
                    <select
                      value={editLoader}
                      onChange={(e) => {
                        setEditLoader(e.target.value as ModLoader);
                        setEditLoaderVersion("");
                      }}
                      className={`${INPUT} w-full capitalize`}
                    >
                      {LOADERS.map((l) => (
                        <option key={l} value={l}>
                          {l}
                        </option>
                      ))}
                    </select>
                  </label>
                  <label className="space-y-1">
                    <span className="text-zinc-500">Loader Version</span>
                    <select
                      disabled={editLoader === "vanilla"}
                      value={editLoaderVersion}
                      onChange={(e) => setEditLoaderVersion(e.target.value)}
                      className={`${INPUT} w-full disabled:opacity-50`}
                    >
                      <option value="">
                        {editLoader === "vanilla" ? "No loader" : "Latest compatible"}
                      </option>
                      {editLoaderVersion &&
                        !editLoaderVersions.some(
                          (lv) => lv.version === editLoaderVersion
                        ) && (
                          <option value={editLoaderVersion}>
                            {editLoaderVersion} (current)
                          </option>
                        )}
                      {editLoaderVersions.slice(0, 30).map((lv) => (
                        <option key={lv.version} value={lv.version}>
                          {lv.version} {lv.stable ? "(stable)" : ""}
                        </option>
                      ))}
                    </select>
                  </label>
                  <label className="space-y-1">
                    <span className="text-zinc-500">Java Executable (optional)</span>
                    <input
                      type="text"
                      value={editJava}
                      onChange={(e) => setEditJava(e.target.value)}
                      placeholder="Use global / auto-detect"
                      className={`${INPUT} w-full font-mono`}
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-zinc-500">Min RAM (MB)</span>
                    <input
                      type="number"
                      min={256}
                      step={256}
                      value={editMinMem}
                      onChange={(e) => setEditMinMem(e.target.value)}
                      placeholder="Global default"
                      className={`${INPUT} w-full`}
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-zinc-500">Max RAM (MB)</span>
                    <input
                      type="number"
                      min={512}
                      step={256}
                      value={editMaxMem}
                      onChange={(e) => setEditMaxMem(e.target.value)}
                      placeholder="Global default"
                      className={`${INPUT} w-full`}
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-zinc-500">Window Width</span>
                    <input
                      type="number"
                      min={640}
                      value={editWidth}
                      onChange={(e) => setEditWidth(e.target.value)}
                      placeholder="Global default"
                      className={`${INPUT} w-full`}
                    />
                  </label>
                  <label className="space-y-1">
                    <span className="text-zinc-500">Window Height</span>
                    <input
                      type="number"
                      min={480}
                      value={editHeight}
                      onChange={(e) => setEditHeight(e.target.value)}
                      placeholder="Global default"
                      className={`${INPUT} w-full`}
                    />
                  </label>
                  <label className="space-y-1 md:col-span-2">
                    <span className="text-zinc-500">JVM Arguments</span>
                    <input
                      type="text"
                      value={editJvmArgs}
                      onChange={(e) => setEditJvmArgs(e.target.value)}
                      placeholder="-XX:+UseG1GC ..."
                      className={`${INPUT} w-full font-mono`}
                    />
                  </label>
                </div>

                <div className="flex items-center gap-2">
                  <button
                    type="submit"
                    disabled={busy}
                    className="inline-flex items-center gap-1.5 rounded-xl bg-accent px-4 py-2 font-semibold text-white disabled:opacity-50"
                  >
                    <Save className="h-3.5 w-3.5" />
                    {busy ? "Saving..." : "Save Instance Settings"}
                  </button>
                  <span className="text-[11px] font-mono text-zinc-500">
                    {selected.gameDir}
                  </span>
                </div>

                <div className="rounded-xl bg-surface-0/60 p-3">
                  <div className="font-semibold text-zinc-800 dark:text-zinc-200">
                    Export &amp; Modpack Packaging
                  </div>
                  <div className="mt-2 flex flex-wrap gap-2">
                    <input
                      type="text"
                      value={exportPath}
                      onChange={(e) => setExportPath(e.target.value)}
                      className={`${INPUT} min-w-[220px] flex-1 font-mono`}
                    />
                    <button
                      type="button"
                      disabled={busy || !exportPath.trim()}
                      onClick={async () => {
                        setBusy(true);
                        try {
                          await launcherApi.exportInstanceMrpack(
                            selected.id,
                            exportPath.trim()
                          );
                          setStatusMsg(`Exported modpack to ${exportPath.trim()}`);
                        } catch (err) {
                          onError((err as { message: string }).message);
                        } finally {
                          setBusy(false);
                        }
                      }}
                      className="inline-flex items-center gap-2 rounded-xl border border-zinc-200/80 px-3.5 py-2 font-medium dark:border-white/[0.08]"
                    >
                      <Download className="h-3.5 w-3.5" />
                      Export .mrpack
                    </button>
                    <button
                      type="button"
                      disabled={busy || !exportPath.trim()}
                      onClick={async () => {
                        const basePath = exportPath.trim().replace(/\.mrpack$/i, ".zip");
                        const zipPath = basePath.toLowerCase().endsWith(".zip")
                          ? basePath
                          : `${basePath}.zip`;
                        setBusy(true);
                        try {
                          await launcherApi.exportInstance(selected.id, zipPath);
                          setStatusMsg(`Exported instance archive to ${zipPath}`);
                        } catch (err) {
                          onError((err as { message: string }).message);
                        } finally {
                          setBusy(false);
                        }
                      }}
                      className="inline-flex items-center gap-2 rounded-xl border border-zinc-200/80 px-3.5 py-2 font-medium dark:border-white/[0.08]"
                    >
                      <Download className="h-3.5 w-3.5" />
                      Export .zip
                    </button>
                  </div>
                </div>
              </form>
            )}
          </div>
        )}
      </div>
    </div>
  );
}
