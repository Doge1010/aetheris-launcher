import { useEffect, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  Boxes,
  Check,
  Copy,
  Download,
  ExternalLink,
  FolderArchive,
  FolderOpen,
  Layers,
  Loader2,
  Package,
  Puzzle,
  Search,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { launcherApi } from "../services/launcherApi";
import type {
  DownloadProgress,
  InstanceSummary,
  ModSearchFilterSource,
  ModSearchResult,
  ModVersionInfo,
  NavFocus,
  NavRoute,
} from "../types/launcher";

interface ModpacksPageProps {
  instances: InstanceSummary[];
  /** Live telemetry for the running modpack install (files completed, current file, bytes). */
  downloadProgress: DownloadProgress | null;
  onInstalled: () => Promise<void>;
  onNavigate: (route: NavRoute, focus?: NavFocus) => void;
  onError: (msg: string) => void;
  onCancelDownload: () => void;
  /** Clears the shared download telemetry when an install starts/finishes. */
  onClearDownloadProgress: () => void;
}

const INPUT =
  "rounded-xl border border-zinc-200/80 bg-surface-1 px-3 py-2 text-xs outline-none focus:border-accent dark:border-white/[0.08]";

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

function archiveLabel(path: string): string {
  return path.split(/[\\/]/).pop() || "modpack archive";
}

function formatDownloads(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return `${n}`;
}

export function ModpacksPage({
  instances,
  downloadProgress,
  onInstalled,
  onNavigate,
  onError,
  onCancelDownload,
  onClearDownloadProgress,
}: ModpacksPageProps) {
  const [query, setQuery] = useState("");
  const [source, setSource] = useState<ModSearchFilterSource>("all");
  const [results, setResults] = useState<ModSearchResult[]>([]);
  const [searching, setSearching] = useState(false);
  const [hasSearched, setHasSearched] = useState(false);
  const [selectedPack, setSelectedPack] = useState<ModSearchResult | null>(null);
  const [packVersions, setPackVersions] = useState<ModVersionInfo[]>([]);
  const [loadingVersions, setLoadingVersions] = useState(false);
  const [versionsError, setVersionsError] = useState<string | null>(null);
  const [versionFilter, setVersionFilter] = useState("");
  const [archivePath, setArchivePath] = useState("");
  const [busy, setBusy] = useState(false);
  // Label of the modpack currently being downloaded/installed, or null when idle.
  const [installLabel, setInstallLabel] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  // Instance created by the last install/import, so the notice can link straight to it.
  const [noticeInstanceId, setNoticeInstanceId] = useState<string | null>(null);
  const [exportTargetId, setExportTargetId] = useState<string | null>(null);
  const [exportPath, setExportPath] = useState("");
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);

  // Show popular modpacks straight away so there is always something to install.
  useEffect(() => {
    let cancelled = false;
    (async () => {
      setSearching(true);
      try {
        const hits = await launcherApi.searchMods({
          query: "",
          mcVersion: null,
          loader: null,
          sort: "downloads",
          source: "all",
          projectType: "modpack",
          offset: 0,
          limit: 24,
        });
        if (!cancelled) {
          setResults(hits);
          // Pre-select the top pack so its versions and install buttons are visible right away.
          if (hits.length > 0) void handleInspectPack(hits[0]);
        }
      } catch (err) {
        if (!cancelled) onError((err as { message: string }).message);
      } finally {
        if (!cancelled) setSearching(false);
      }
    })();
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Drag-and-drop a local .mrpack or CurseForge .zip anywhere onto this page to import it.
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;
    void getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type !== "drop") return;
        const archives = event.payload.paths.filter((p) => {
          const lower = p.toLowerCase();
          return lower.endsWith(".mrpack") || lower.endsWith(".zip");
        });
        if (archives.length === 0) return;
        void (async () => {
          setBusy(true);
          try {
            for (const archive of archives) {
              setInstallLabel(archiveLabel(archive));
              onClearDownloadProgress();
              try {
                const res = await launcherApi.installModpackFile(archive);
                await onInstalled();
                setNotice(
                  `Imported "${res.instance.name}" (${res.downloadedFiles} files, ${res.extractedOverrides} overrides)`
                );
                setNoticeInstanceId(res.instance.id);
              } finally {
                onClearDownloadProgress();
                setInstallLabel(null);
              }
            }
          } catch (err) {
            onError((err as { message: string }).message);
          } finally {
            setInstallLabel(null);
            onClearDownloadProgress();
            setBusy(false);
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
  }, [onInstalled, onError, onClearDownloadProgress]);

  async function handleSearch(e: React.FormEvent) {
    e.preventDefault();
    setBusy(true);
    setSearching(true);
    setHasSearched(true);
    try {
      const hits = await launcherApi.searchMods({
        query: query.trim(),
        mcVersion: null,
        loader: null,
        sort: query.trim() ? "relevance" : "downloads",
        source,
        projectType: "modpack",
        offset: 0,
        limit: 24,
      });
      setResults(hits);
    } catch (err) {
      onError((err as { message: string }).message);
    } finally {
      setBusy(false);
      setSearching(false);
    }
  }

  async function handleInspectPack(pack: ModSearchResult) {
    setSelectedPack(pack);
    setPackVersions([]);
    setVersionsError(null);
    setVersionFilter("");
    setLoadingVersions(true);
    try {
      const versions = await launcherApi.listModVersions(pack.source, pack.id);
      setPackVersions(versions);
    } catch (err) {
      const message = (err as { message: string }).message;
      setVersionsError(message);
      onError(message);
    } finally {
      setLoadingVersions(false);
    }
  }

  function openProjectPage(pack: ModSearchResult) {
    void openUrl(pack.webUrl).catch(() => onError("Unable to open browser"));
  }

  function isDownloadable(ver: ModVersionInfo): boolean {
    return Boolean(ver.downloadUrl) && !ver.externalDownloadRequired;
  }

  /** Shows the loading panel for the duration of a modpack install. */
  async function trackInstall<T>(label: string, work: () => Promise<T>): Promise<T> {
    setInstallLabel(label);
    onClearDownloadProgress();
    try {
      return await work();
    } finally {
      onClearDownloadProgress();
      setInstallLabel(null);
    }
  }

  async function runInstall(
    pack: ModSearchResult,
    ver: ModVersionInfo,
    url: string
  ) {
    const res = await trackInstall(
      `${pack.title} ${ver.versionNumber}`.trim(),
      () =>
        launcherApi.installModpackUrl(
          url,
          ver.filename,
          ver.sha1 ?? undefined,
          pack.title,
          {
            source: pack.source,
            projectId: pack.id,
            versionId: ver.versionId,
            versionNumber: ver.versionNumber,
          }
        )
    );
    await onInstalled();
    setNotice(
      `Installed "${res.instance.name}" (${res.downloadedFiles} files, ${res.extractedOverrides} overrides)${
        res.externalManualFiles.length > 0
          ? ` — manual download needed for: ${res.externalManualFiles.join(", ")}`
          : ""
      }`
    );
    setNoticeInstanceId(res.instance.id);
  }

  async function handleInstallVersion(
    pack: ModSearchResult,
    ver: ModVersionInfo
  ) {
    if (!ver.downloadUrl || !isDownloadable(ver)) {
      onError(
        `${pack.title} ${ver.versionNumber} does not expose an automated download URL (CurseForge third-party restriction). Download the pack from its project page and import the archive.`
      );
      openProjectPage(pack);
      return;
    }
    setBusy(true);
    try {
      await runInstall(pack, ver, ver.downloadUrl);
    } catch (err) {
      onError((err as { message: string }).message);
    } finally {
      setBusy(false);
    }
  }

  async function handleQuickInstall(pack: ModSearchResult) {
    setBusy(true);
    setSelectedPack(pack);
    setPackVersions([]);
    setVersionsError(null);
    setVersionFilter("");
    setLoadingVersions(true);
    try {
      const versions = await launcherApi.listModVersions(pack.source, pack.id);
      setPackVersions(versions);
      const preferred = versions.find(isDownloadable);
      if (!preferred || !preferred.downloadUrl) {
        onError(
          versions.length === 0
            ? `${pack.title} has no published versions to install.`
            : `${pack.title} only offers externally hosted downloads (CurseForge third-party restriction). Use "Project Page" to download the archive and import it above.`
        );
        return;
      }
      await runInstall(pack, preferred, preferred.downloadUrl);
    } catch (err) {
      onError((err as { message: string }).message);
    } finally {
      setLoadingVersions(false);
      setBusy(false);
    }
  }

  // Loading-bar math for the install panel (totalFiles === 0 = indeterminate phase).
  const installDone = downloadProgress?.completedFiles ?? 0;
  const installTotal = downloadProgress?.totalFiles ?? 0;
  const installPct =
    installTotal > 0
      ? Math.min(100, Math.round((installDone / installTotal) * 100))
      : 0;
  const installIndeterminate = installTotal === 0;

  const normalizedFilter = versionFilter.trim().toLowerCase();
  const visibleVersions = normalizedFilter
    ? packVersions.filter((ver) =>
        [ver.versionNumber, ver.name, ...ver.gameVersions, ...ver.loaders].some((field) =>
          field.toLowerCase().includes(normalizedFilter)
        )
      )
    : packVersions;

  async function handleImportArchive(e: React.FormEvent) {
    e.preventDefault();
    if (!archivePath.trim()) return;
    setBusy(true);
    try {
      const res = await trackInstall(archiveLabel(archivePath.trim()), () =>
        launcherApi.installModpackFile(archivePath.trim())
      );
      setArchivePath("");
      await onInstalled();
      setNotice(
        `Imported "${res.instance.name}" (${res.downloadedFiles} files, ${res.extractedOverrides} overrides)`
      );
      setNoticeInstanceId(res.instance.id);
    } catch (err) {
      onError((err as { message: string }).message);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex h-full flex-col gap-5 p-6 md:p-8">
      <header>
        <h1 className="text-2xl font-semibold tracking-tight text-zinc-900 dark:text-white">
          Modpacks
        </h1>
        <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
          Browse, install, import, and customize Modrinth (.mrpack) &amp; CurseForge modpacks — or
          drag &amp; drop a local .mrpack / .zip archive anywhere on this page
        </p>
      </header>

      <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
        <form onSubmit={handleSearch} className="flex gap-2">
          <div className="relative flex-1">
            <Search className="absolute left-3 top-2.5 h-4 w-4 text-zinc-400" />
            <input
              type="text"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search modpacks (Fabulously Optimized, All the Mods...)"
              className="w-full rounded-xl border border-zinc-200/80 bg-surface-1 py-2 pl-9 pr-3 text-xs outline-none focus:border-accent dark:border-white/[0.08]"
            />
          </div>
          <select
            value={source}
            onChange={(e) => setSource(e.target.value as ModSearchFilterSource)}
            className={INPUT}
          >
            <option value="all">All</option>
            <option value="modrinth">Modrinth</option>
            <option value="curseforge">CurseForge</option>
          </select>
          <button
            type="submit"
            disabled={busy}
            className="inline-flex items-center gap-1.5 rounded-xl bg-accent px-4 py-2 text-xs font-semibold text-white"
          >
            <Search className="h-3.5 w-3.5" />
            Search
          </button>
        </form>

        <form onSubmit={handleImportArchive} className="flex gap-2">
          <input
            type="text"
            value={archivePath}
            onChange={(e) => setArchivePath(e.target.value)}
            placeholder="Local .mrpack or CurseForge .zip path..."
            className={`${INPUT} flex-1 font-mono`}
          />
          <button
            type="submit"
            disabled={busy || !archivePath.trim()}
            className="inline-flex items-center gap-1.5 rounded-xl border border-zinc-200/80 px-4 py-2 text-xs font-medium disabled:opacity-50 dark:border-white/[0.08]"
          >
            <Upload className="h-3.5 w-3.5" />
            Import
          </button>
        </form>
      </div>

      {installLabel && (
        <div
          role="status"
          aria-live="polite"
          aria-busy="true"
          className="rounded-2xl border border-accent/30 bg-accent/[0.06] p-4 text-xs"
        >
          <div className="flex flex-wrap items-start justify-between gap-3">
            <div className="flex min-w-0 items-start gap-3">
              <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-accent/15 text-accent">
                <Loader2 className="h-4 w-4 animate-spin" />
              </span>
              <div className="min-w-0">
                <div className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                  Installing {installLabel}…
                </div>
                <div className="mt-0.5 truncate text-zinc-500 dark:text-zinc-400">
                  {downloadProgress
                    ? `${downloadProgress.operation}${
                        downloadProgress.currentFile
                          ? ` · ${downloadProgress.currentFile}`
                          : ""
                      }`
                    : "Starting the download…"}
                </div>
              </div>
            </div>
            <div className="flex shrink-0 items-center gap-2">
              {!installIndeterminate && (
                <span className="font-mono text-zinc-700 dark:text-zinc-300">
                  {installDone}/{installTotal} files · {installPct}%
                </span>
              )}
              <button
                type="button"
                onClick={onCancelDownload}
                className="inline-flex items-center gap-1 rounded-lg border border-rose-500/30 bg-rose-500/10 px-2.5 py-1 text-[11px] font-medium text-rose-700 hover:bg-rose-500/20 dark:text-rose-300"
              >
                <X className="h-3 w-3" />
                Cancel
              </button>
            </div>
          </div>
          <div
            className="mt-3 h-2 w-full overflow-hidden rounded-full bg-zinc-200 dark:bg-white/[0.08]"
            role="progressbar"
            aria-label={`Installing ${installLabel}`}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={installIndeterminate ? undefined : installPct}
          >
            {installIndeterminate ? (
              <div className="h-full w-1/3 animate-pulse rounded-full bg-accent" />
            ) : (
              <div
                className="h-full rounded-full bg-accent transition-all duration-200"
                style={{ width: `${Math.max(installPct, 3)}%` }}
              />
            )}
          </div>
          <div className="mt-2 flex flex-wrap items-center justify-between gap-2 text-[11px] text-zinc-500 dark:text-zinc-400">
            <span>
              {installIndeterminate
                ? downloadProgress?.operation === "Extracting overrides"
                  ? "Unpacking configs, resource packs and overrides…"
                  : "This can take a moment — keep this window open."
                : downloadProgress && downloadProgress.totalBytes > 0
                  ? `${formatBytes(downloadProgress.downloadedBytes)} of ${formatBytes(downloadProgress.totalBytes)} downloaded`
                  : "Downloading modpack files…"}
            </span>
            <span>The new instance appears in Instances as soon as it finishes.</span>
          </div>
        </div>
      )}

      {notice && (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-4 py-2.5 text-xs text-emerald-700 dark:text-emerald-300">
          <span className="min-w-0 flex-1 break-words">{notice}</span>
          {noticeInstanceId &&
            instances.some((i) => i.id === noticeInstanceId) && (
              <button
                type="button"
                onClick={() =>
                  onNavigate("instances", {
                    instanceId: noticeInstanceId,
                    tab: "mods",
                  })
                }
                className="inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 font-semibold text-white"
              >
                <FolderOpen className="h-3.5 w-3.5" />
                Open in Instances
              </button>
            )}
        </div>
      )}

      <div className="grid grid-cols-1 gap-4 lg:grid-cols-3">
        {/* Results */}
        <div className="grid grid-cols-1 gap-3 md:grid-cols-2 lg:col-span-2">
          {results.length > 0 && (
            <div className="flex items-center justify-between text-xs text-zinc-500 dark:text-zinc-400 md:col-span-2">
              <span className="font-medium">
                {hasSearched && query.trim()
                  ? `Results for "${query.trim()}"`
                  : "Popular modpacks"}
              </span>
              <span>{results.length} packs</span>
            </div>
          )}
          {results.length === 0 ? (
            <div className="rounded-2xl border border-dashed border-zinc-300/70 p-8 text-center text-xs text-zinc-500 dark:border-white/[0.08] md:col-span-2">
              {searching
                ? "Loading popular modpacks..."
                : "No modpacks matched. Try a different search, or import a local archive to get started."}
            </div>
          ) : (
            results.map((pack) => (
              <div
                key={`${pack.source}:${pack.id}`}
                className={`flex flex-col justify-between gap-3 rounded-2xl border bg-surface-1 p-4 dark:bg-surface-1 ${
                  selectedPack?.id === pack.id && selectedPack.source === pack.source
                    ? "border-accent/60"
                    : "border-zinc-200/80 dark:border-white/[0.06]"
                }`}
              >
                <div className="flex min-w-0 items-start gap-3">
                  {pack.iconUrl ? (
                    <img
                      src={pack.iconUrl}
                      alt=""
                      className="h-12 w-12 shrink-0 rounded-xl object-cover"
                    />
                  ) : (
                    <span className="flex h-12 w-12 shrink-0 items-center justify-center rounded-xl bg-accent/15 text-accent">
                      <FolderArchive className="h-5 w-5" />
                    </span>
                  )}
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="truncate text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                        {pack.title}
                      </span>
                      <span className="rounded-md bg-accent/15 px-1.5 py-0.5 text-[10px] font-semibold uppercase text-accent">
                        {pack.source}
                      </span>
                    </div>
                    <div className="text-[11px] text-zinc-500">
                      {pack.author ? `by ${pack.author} · ` : ""}
                      {formatDownloads(pack.downloads)} downloads
                    </div>
                    <p className="mt-1 line-clamp-2 text-xs text-zinc-500 dark:text-zinc-400">
                      {pack.description}
                    </p>
                  </div>
                </div>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => handleQuickInstall(pack)}
                    title="Install the newest downloadable version of this modpack"
                    className="inline-flex flex-1 items-center justify-center gap-1.5 rounded-xl bg-accent px-3 py-2 text-xs font-semibold text-white disabled:opacity-50"
                  >
                    <Download className="h-3.5 w-3.5" />
                    Install Latest
                  </button>
                  <button
                    type="button"
                    disabled={busy || loadingVersions}
                    onClick={() => handleInspectPack(pack)}
                    className="inline-flex flex-1 items-center justify-center gap-1.5 rounded-xl border border-zinc-200/80 px-3 py-2 text-xs font-medium hover:border-accent/50 disabled:opacity-50 dark:border-white/[0.08]"
                  >
                    <Layers className="h-3.5 w-3.5" />
                    Details &amp; Versions
                  </button>
                  <button
                    type="button"
                    onClick={() => openProjectPage(pack)}
                    title="Open project page"
                    className="rounded-xl border border-zinc-200/80 p-2 dark:border-white/[0.08]"
                  >
                    <ExternalLink className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            ))
          )}
        </div>

        {/* Pack details */}
        <div className="rounded-2xl border border-zinc-200/80 bg-surface-1 p-4 dark:border-white/[0.06]">
          <h2 className="flex items-center gap-1.5 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
            <FolderArchive className="h-4 w-4 shrink-0 text-accent" />
            {selectedPack ? selectedPack.title : "Select a modpack"}
          </h2>
          {!selectedPack ? (
            <p className="mt-2 text-xs text-zinc-500">
              Choose a modpack to view screenshots, supported Minecraft versions, required loaders, and installable versions.
            </p>
          ) : (
            <>
              <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
                {selectedPack.description}
              </p>
              {selectedPack.galleryUrls.length > 0 && (
                <div className="mt-3 flex gap-2 overflow-x-auto pb-1">
                  {selectedPack.galleryUrls.slice(0, 5).map((url) => (
                    <img
                      key={url}
                      src={url}
                      alt={`${selectedPack.title} screenshot`}
                      className="h-20 w-32 shrink-0 rounded-lg object-cover"
                    />
                  ))}
                </div>
              )}
              {packVersions.length > 0 && (
                <div className="mt-3 flex items-center gap-2">
                  <input
                    type="text"
                    value={versionFilter}
                    onChange={(e) => setVersionFilter(e.target.value)}
                    placeholder="Filter versions (e.g. 1.21.4 or fabric)"
                    className={`${INPUT} w-full`}
                  />
                </div>
              )}
              {packVersions.length > 1 && (
                <div className="mt-1.5 text-[11px] text-zinc-500">
                  Showing {visibleVersions.length} of {packVersions.length} versions
                </div>
              )}
              <div className="mt-2 max-h-[380px] space-y-2 overflow-y-auto">
                {loadingVersions && (
                  <div className="text-xs text-zinc-500">Loading versions...</div>
                )}
                {!loadingVersions && versionsError && (
                  <div className="rounded-lg border border-rose-500/30 bg-rose-500/10 p-2.5 text-[11px] text-rose-700 dark:text-rose-300">
                    Could not load versions: {versionsError}
                  </div>
                )}
                {!loadingVersions && !versionsError && packVersions.length === 0 && (
                  <div className="text-xs text-zinc-500">
                    No versions found for this modpack.
                  </div>
                )}
                {!loadingVersions &&
                  !versionsError &&
                  packVersions.length > 0 &&
                  visibleVersions.length === 0 && (
                    <div className="text-xs text-zinc-500">
                      No versions match "{versionFilter.trim()}".
                    </div>
                  )}
                {!loadingVersions &&
                  visibleVersions.map((ver) => (
                    <div
                      key={ver.versionId}
                      className="rounded-xl border border-zinc-200/60 bg-surface-0/50 p-2.5 text-xs dark:border-white/[0.06]"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <div className="min-w-0">
                          <div className="truncate font-medium">
                            {ver.versionNumber}
                          </div>
                          <div className="truncate text-[11px] text-zinc-500">
                            MC {ver.gameVersions.slice(0, 3).join(", ")}
                            {ver.loaders.length > 0
                              ? ` · ${ver.loaders.join(", ")}`
                              : ""}
                          </div>
                        </div>
                        {isDownloadable(ver) ? (
                          <button
                            type="button"
                            disabled={busy}
                            onClick={() => handleInstallVersion(selectedPack, ver)}
                            className="inline-flex shrink-0 items-center gap-1 rounded-lg bg-accent px-2.5 py-1.5 text-[11px] font-semibold text-white disabled:opacity-50"
                          >
                            <Download className="h-3 w-3" />
                            Install
                          </button>
                        ) : (
                          <button
                            type="button"
                            onClick={() => openProjectPage(selectedPack)}
                            title="Open the project page to download this file manually"
                            className="inline-flex shrink-0 items-center gap-1 rounded-lg border border-zinc-300/80 px-2.5 py-1.5 text-[11px] font-medium dark:border-white/[0.12]"
                          >
                            <ExternalLink className="h-3 w-3" />
                            Project Page
                          </button>
                        )}
                      </div>
                      {!isDownloadable(ver) && (
                        <div className="mt-1.5 text-[11px] text-amber-500 dark:text-amber-400">
                          External download required — open the project page, download the archive, and import it above.
                        </div>
                      )}
                    </div>
                  ))}
              </div>
            </>
          )}
        </div>
      </div>

      {/* Installed packs / instances */}
      <section className="rounded-2xl border border-zinc-200/80 bg-surface-1 p-4 text-xs dark:border-white/[0.06]">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="flex items-center gap-2 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
              <Package className="h-4 w-4 text-accent" />
              Installed Packs &amp; Instances
            </h2>
            <p className="mt-0.5 text-[11px] text-zinc-500">
              Customize mods, change mod versions, and update individual mods from the Instances page.
            </p>
          </div>
          <button
            type="button"
            onClick={() => onNavigate("instances")}
            className="inline-flex items-center gap-1.5 rounded-lg bg-accent/15 px-3 py-1.5 font-semibold text-accent"
          >
            <Boxes className="h-3.5 w-3.5" />
            Open Instance Manager
          </button>
        </div>

        {instances.length === 0 ? (
          <div className="mt-3 rounded-xl border border-dashed border-zinc-300/70 p-4 text-center text-zinc-500 dark:border-white/[0.08]">
            No instances installed yet. Install a modpack above or create a custom instance.
          </div>
        ) : (
          <div className="mt-3 space-y-2">
            {instances.map((inst) => (
              <div
                key={inst.id}
                className="rounded-xl border border-zinc-200/70 bg-surface-0/50 px-3 py-2.5 dark:border-white/[0.06]"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div className="min-w-0">
                    <div className="truncate font-semibold text-zinc-900 dark:text-zinc-100">
                      {inst.name}{" "}
                      <span className="font-normal text-zinc-500">
                        · {inst.mcVersion} · {inst.modLoader}
                        {inst.loaderVersion ? ` ${inst.loaderVersion}` : ""}
                      </span>
                    </div>
                    <div className="truncate text-[11px] text-zinc-500">
                      {inst.description || "No description"} ·{" "}
                      {inst.lastPlayedAt
                        ? `last played ${new Date(inst.lastPlayedAt).toLocaleDateString()}`
                        : "never played"}
                    </div>
                  </div>
                  <div className="flex flex-wrap items-center gap-2">
                    <button
                      type="button"
                      onClick={() =>
                        onNavigate("instances", {
                          instanceId: inst.id,
                          tab: "mods",
                        })
                      }
                      className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200/80 px-2.5 py-1 dark:border-white/[0.08]"
                    >
                      <Puzzle className="h-3.5 w-3.5" />
                      Manage Mods
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        setExportTargetId(
                          exportTargetId === inst.id ? null : inst.id
                        );
                        setExportPath(`${inst.gameDir}/../${inst.id}.mrpack`);
                      }}
                      className="inline-flex items-center gap-1 rounded-lg border border-zinc-200/80 px-2.5 py-1 dark:border-white/[0.08]"
                    >
                      <Download className="h-3 w-3" />
                      Export .mrpack
                    </button>
                    <button
                      type="button"
                      title="Duplicate instance"
                      onClick={async () => {
                        try {
                          await launcherApi.duplicateInstance(inst.id);
                          await onInstalled();
                        } catch (err) {
                          onError((err as { message: string }).message);
                        }
                      }}
                      className="rounded-lg border border-zinc-200/80 p-1.5 dark:border-white/[0.08]"
                    >
                      <Copy className="h-3.5 w-3.5" />
                    </button>
                    {confirmDeleteId === inst.id ? (
                      <button
                        type="button"
                        onClick={async () => {
                          try {
                            await launcherApi.deleteInstance(inst.id);
                            setConfirmDeleteId(null);
                            await onInstalled();
                          } catch (err) {
                            onError((err as { message: string }).message);
                          }
                        }}
                        className="inline-flex items-center gap-1.5 rounded-lg bg-rose-600 px-2.5 py-1 font-semibold text-white"
                      >
                        <Check className="h-3.5 w-3.5" />
                        Confirm Delete
                      </button>
                    ) : (
                      <button
                        type="button"
                        title="Delete instance"
                        onClick={() => setConfirmDeleteId(inst.id)}
                        className="rounded-lg border border-rose-500/30 p-1.5 text-rose-400"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                      </button>
                    )}
                  </div>
                </div>

                {exportTargetId === inst.id && (
                  <div className="mt-2 flex flex-wrap gap-2">
                    <input
                      type="text"
                      value={exportPath}
                      onChange={(e) => setExportPath(e.target.value)}
                      className="min-w-[220px] flex-1 rounded-xl border border-zinc-200/80 bg-surface-0 px-3 py-2 font-mono outline-none focus:border-accent dark:border-white/[0.08]"
                    />
                    <button
                      type="button"
                      disabled={busy || !exportPath.trim()}
                      onClick={async () => {
                        setBusy(true);
                        try {
                          await launcherApi.exportInstanceMrpack(
                            inst.id,
                            exportPath.trim()
                          );
                          setNotice(`Exported "${inst.name}" to ${exportPath.trim()}`);
                          setExportTargetId(null);
                        } catch (err) {
                          onError((err as { message: string }).message);
                        } finally {
                          setBusy(false);
                        }
                      }}
                      className="inline-flex items-center gap-1.5 rounded-xl bg-accent px-3 py-2 font-semibold text-white disabled:opacity-50"
                    >
                      <Download className="h-3.5 w-3.5" />
                      Export Now
                    </button>
                  </div>
                )}
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
}
