import { useEffect, useMemo, useState } from "react";
import { convertFileSrc } from "@tauri-apps/api/core";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  Bell,
  Boxes,
  Clock,
  Cpu,
  ExternalLink,
  FolderOpen,
  HardDrive,
  Loader2,
  Play,
  RefreshCw,
  ShieldCheck,
  Square,
  Terminal,
  User,
  X,
} from "lucide-react";
import { launcherApi } from "../services/launcherApi";
import type {
  DirectoryTarget,
  DownloadProgress,
  GameProcessSummary,
  LauncherBootstrap,
  NavRoute,
  UpdateCheckResult,
  VersionManifestV2,
} from "../types/launcher";

interface HomePageProps {
  bootstrap: LauncherBootstrap;
  manifest: VersionManifestV2 | null;
  loadingManifest: boolean;
  downloadProgress: DownloadProgress | null;
  launching: boolean;
  /** Friendly name of what is launching right now (instance, server or version). */
  launchLabel: string | null;
  runningGames: GameProcessSummary[];
  /** Maps a running process (runId) to the instance it was launched from. */
  runInstances: Record<string, string>;
  onOpenAccounts: () => void;
  onRefreshManifest: () => void;
  onLaunchInstance: (instanceId: string) => void;
  onLaunchVanilla: (versionId: string, offlinePlayerName: string) => void;
  onCancelDownload: () => void;
  onStopGame: (runId: string) => void;
  onNavigate: (route: NavRoute) => void;
  onOpenDir: (target: DirectoryTarget) => void;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

function formatPlayed(iso: string | null): string {
  if (!iso) return "Never played";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "Never played";
  return `Last played ${date.toLocaleString()}`;
}

export function HomePage({
  bootstrap,
  manifest,
  loadingManifest,
  downloadProgress,
  launching,
  launchLabel,
  runningGames,
  runInstances,
  onOpenAccounts,
  onRefreshManifest,
  onLaunchInstance,
  onLaunchVanilla,
  onCancelDownload,
  onStopGame,
  onNavigate,
  onOpenDir,
}: HomePageProps) {
  const [selectedInstanceId, setSelectedInstanceId] = useState<string>(
    bootstrap.settings.minecraft.defaultInstanceId ??
      bootstrap.instances[0]?.id ??
      "__vanilla__"
  );
  const [selectedVersion, setSelectedVersion] = useState(
    bootstrap.settings.minecraft.defaultVersion
  );
  const [includeSnapshots, setIncludeSnapshots] = useState(false);
  const [expandedRunId, setExpandedRunId] = useState<string | null>(null);
  const [launcherUpdate, setLauncherUpdate] =
    useState<UpdateCheckResult | null>(null);

  // Keep the selection valid when instances are renamed, deleted or imported
  // while the Home page is mounted (initial state alone would go stale).
  useEffect(() => {
    setSelectedInstanceId((current) => {
      if (current === "__vanilla__") return current;
      if (bootstrap.instances.some((i) => i.id === current)) return current;
      const preferred = bootstrap.instances.find(
        (i) => i.id === bootstrap.settings.minecraft.defaultInstanceId
      );
      return preferred?.id ?? bootstrap.instances[0]?.id ?? "__vanilla__";
    });
  }, [bootstrap.instances, bootstrap.settings.minecraft.defaultInstanceId]);

  const activeAccount =
    bootstrap.accounts.find((a) => a.isActive) ?? bootstrap.accounts[0] ?? null;

  const selectedInstance =
    bootstrap.instances.find((i) => i.id === selectedInstanceId) ?? null;

  const visibleVersions = useMemo(() => {
    if (!manifest) return [];
    return manifest.versions
      .filter((v) => includeSnapshots || v.type === "release")
      .slice(0, 60);
  }, [manifest, includeSnapshots]);

  const selectedVersionEntry = useMemo(
    () => manifest?.versions.find((v) => v.id === selectedVersion) ?? null,
    [manifest, selectedVersion]
  );

  const recentInstances = useMemo(
    () =>
      [...bootstrap.instances].sort((a, b) => {
        const at = a.lastPlayedAt ? Date.parse(a.lastPlayedAt) : 0;
        const bt = b.lastPlayedAt ? Date.parse(b.lastPlayedAt) : 0;
        return bt - at;
      }),
    [bootstrap.instances]
  );

  const activeCount = runningGames.filter(
    (g) => g.status.state === "running"
  ).length;

  // Steam-style launch control: while the selected instance (or the selected
  // quick-vanilla version) is running, the main button becomes Stop.
  const selectedRunning = selectedInstance
    ? runningGames.find(
        (p) =>
          runInstances[p.runId] === selectedInstance.id &&
          p.status.state === "running"
      )
    : undefined;
  const selectedVanillaRunning = !selectedInstance
    ? runningGames.find(
        (p) =>
          p.status.state === "running" &&
          !runInstances[p.runId] &&
          p.versionId === selectedVersion
      )
    : undefined;
  const heroRunning = selectedRunning ?? selectedVanillaRunning;
  const heroRunningLabel = selectedInstance
    ? selectedInstance.name
    : `Minecraft ${selectedVersion}`;

  const progressPct =
    downloadProgress && downloadProgress.totalFiles > 0
      ? Math.min(
          100,
          Math.round(
            (downloadProgress.completedFiles / downloadProgress.totalFiles) * 100
          )
        )
      : 0;

  // Non-blocking launcher self-update notice (only when an update repo is configured).
  useEffect(() => {
    const repo = bootstrap.settings.integrations.updateRepo?.trim();
    setLauncherUpdate(null);
    if (!repo) {
      return;
    }
    let cancelled = false;
    void (async () => {
      try {
        const res = await launcherApi.checkLauncherUpdates(repo);
        if (!cancelled && res.updateAvailable) {
          setLauncherUpdate(res);
        }
      } catch {
        // Update checks are best-effort notifications; never interrupt the Home screen.
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [bootstrap.settings.integrations.updateRepo]);

  function handlePlay() {
    if (selectedInstance) {
      onLaunchInstance(selectedInstance.id);
    } else {
      onLaunchVanilla(selectedVersion, activeAccount?.username ?? "Player");
    }
  }

  const bgPath = bootstrap.settings.theme.customBackgroundPath;
  let bgUrl: string | null = null;
  if (bgPath) {
    try {
      bgUrl = convertFileSrc(bgPath);
    } catch {
      bgUrl = null;
    }
  }

  return (
    <div className="flex h-full flex-col gap-6 p-6 md:p-8">
      {/* Hero Launch Surface */}
      <section className="relative overflow-hidden rounded-3xl border border-zinc-200/80 bg-surface-1 p-6 shadow-sm dark:border-white/[0.08] md:p-8">
        {bgUrl ? (
          <>
            <div
              className="absolute inset-0 bg-cover bg-center"
              style={{ backgroundImage: `url("${bgUrl}")` }}
            />
            <div className="absolute inset-0 bg-gradient-to-r from-black/80 via-black/45 to-black/20" />
          </>
        ) : (
          <div
            className="pointer-events-none absolute inset-0 opacity-25"
            style={{
              background:
                "radial-gradient(circle at 85% 20%, rgba(var(--accent-rgb), 0.35), transparent 55%), radial-gradient(circle at 15% 85%, rgba(var(--accent-rgb), 0.14), transparent 50%)",
            }}
          />
        )}

        <div
          className={`relative flex flex-col justify-between gap-8 lg:flex-row lg:items-end ${
            bgUrl ? "text-white" : ""
          }`}
        >
          <div className="space-y-4">
            <div className="inline-flex items-center gap-2 rounded-full border border-accent/25 bg-accent/10 px-3 py-1 text-xs font-medium text-accent">
              <span
                className={`h-1.5 w-1.5 rounded-full ${
                  launching
                    ? "animate-pulse bg-accent"
                    : activeCount > 0
                      ? "bg-emerald-400"
                      : "bg-accent"
                }`}
              />
              {launching
                ? `Launching ${launchLabel ?? "Minecraft"}…`
                : activeCount > 0
                  ? `${activeCount} Minecraft ${activeCount === 1 ? "instance" : "instances"} running`
                  : "Ready to Launch"}
            </div>

            <div>
              <h1
                className={`text-2xl font-semibold tracking-tight md:text-3xl ${
                  bgUrl ? "text-white" : "text-zinc-900 dark:text-white"
                }`}
              >
                {selectedInstance
                  ? selectedInstance.name
                  : `Minecraft ${selectedVersion}`}
              </h1>
              <p
                className={`mt-1.5 max-w-xl text-sm ${
                  bgUrl ? "text-zinc-200" : "text-zinc-600 dark:text-zinc-400"
                }`}
              >
                {selectedInstance
                  ? `${selectedInstance.modLoader.toUpperCase()} · ${selectedInstance.mcVersion}${selectedInstance.loaderVersion ? ` (${selectedInstance.loaderVersion})` : ""}${selectedInstance.description ? ` · ${selectedInstance.description}` : ""}`
                  : `Quick Vanilla · ${bootstrap.settings.minecraft.maxMemoryMb} MB max RAM · ${bootstrap.javaInstallations.length} Java runtimes`}
              </p>
              {!selectedInstance && selectedVersionEntry && (
                <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
                  {selectedVersionEntry.type === "release"
                    ? "Release"
                    : selectedVersionEntry.type === "snapshot"
                      ? "Snapshot"
                      : selectedVersionEntry.type}{" "}
                  · released{" "}
                  {Number.isNaN(Date.parse(selectedVersionEntry.releaseTime))
                    ? selectedVersionEntry.releaseTime
                    : new Date(selectedVersionEntry.releaseTime).toLocaleDateString()}
                </p>
              )}
            </div>

            <div className="flex flex-wrap items-center gap-2.5 pt-1">
              <div className="flex items-center gap-2 rounded-2xl border border-zinc-200/80 bg-surface-0/70 px-3 py-2 text-xs dark:border-white/[0.08] dark:bg-black/25">
                <Boxes className="h-3.5 w-3.5 text-accent" />
                <select
                  value={selectedInstance ? selectedInstance.id : "__vanilla__"}
                  onChange={(e) => setSelectedInstanceId(e.target.value)}
                  className="bg-transparent font-medium text-zinc-900 outline-none dark:text-zinc-100"
                >
                  <option value="__vanilla__" className="bg-surface-1">
                    Quick Vanilla Launch
                  </option>
                  {bootstrap.instances.map((inst) => (
                    <option key={inst.id} value={inst.id} className="bg-surface-1">
                      {inst.name} ({inst.mcVersion} · {inst.modLoader})
                    </option>
                  ))}
                </select>
              </div>

              {!selectedInstance && (
                <>
                  <div className="flex items-center gap-2 rounded-2xl border border-zinc-200/80 bg-surface-0/70 px-3 py-2 text-xs dark:border-white/[0.08] dark:bg-black/25">
                    <select
                      value={selectedVersion}
                      onChange={(e) => setSelectedVersion(e.target.value)}
                      className="bg-transparent font-medium text-zinc-900 outline-none dark:text-zinc-100"
                    >
                      {visibleVersions.length === 0 ? (
                        <option value={selectedVersion}>{selectedVersion}</option>
                      ) : (
                        visibleVersions.map((v) => (
                          <option key={v.id} value={v.id} className="bg-surface-1">
                            {v.id} {v.type !== "release" ? `(${v.type})` : ""}
                          </option>
                        ))
                      )}
                    </select>
                    <button
                      type="button"
                      title="Refresh version manifest"
                      onClick={onRefreshManifest}
                      disabled={loadingManifest}
                      className="rounded-lg p-0.5 text-zinc-500 hover:text-zinc-900 dark:text-zinc-400 dark:hover:text-white"
                    >
                      <RefreshCw
                        className={`h-3.5 w-3.5 ${loadingManifest ? "animate-spin" : ""}`}
                      />
                    </button>
                  </div>

                  <label className="flex cursor-pointer items-center gap-2 rounded-2xl border border-zinc-200/80 bg-surface-0/70 px-3 py-2 text-xs text-zinc-600 dark:border-white/[0.08] dark:bg-black/25 dark:text-zinc-300">
                    <input
                      type="checkbox"
                      checked={includeSnapshots}
                      onChange={(e) => setIncludeSnapshots(e.target.checked)}
                      className="h-3.5 w-3.5 accent-accent"
                    />
                    Snapshots
                  </label>
                </>
              )}

              <button
                type="button"
                onClick={onOpenAccounts}
                className="flex items-center gap-2 rounded-2xl border border-zinc-200/80 bg-surface-0/70 px-3.5 py-2 text-xs transition hover:border-accent/40 dark:border-white/[0.08] dark:bg-black/25"
              >
                {activeAccount?.accountType === "microsoft" ? (
                  <ShieldCheck className="h-4 w-4 text-emerald-400" />
                ) : (
                  <User className="h-4 w-4 text-amber-400" />
                )}
                <span className="font-medium text-zinc-900 dark:text-zinc-100">
                  {activeAccount ? activeAccount.username : "Select / Add Account"}
                </span>
              </button>
            </div>
          </div>

          <div className="flex flex-col items-stretch gap-2 sm:items-end">
            {heroRunning ? (
              <button
                type="button"
                onClick={() => onStopGame(heroRunning.runId)}
                title={`Stop ${heroRunningLabel}`}
                className="group flex items-center justify-center gap-3 rounded-2xl bg-rose-600 px-10 py-4 text-base font-semibold tracking-wide text-white shadow-lg shadow-rose-600/25 ring-1 ring-white/20 transition hover:bg-rose-500"
              >
                <Square className="h-5 w-5 fill-current" />
                <span>STOP</span>
              </button>
            ) : (
              <button
                type="button"
                disabled={launching}
                onClick={handlePlay}
                aria-busy={launching}
                className="group flex items-center justify-center gap-3 rounded-2xl bg-accent px-10 py-4 text-base font-semibold tracking-wide text-white shadow-lg shadow-accent/25 ring-1 ring-white/20 transition hover:brightness-110 disabled:cursor-wait disabled:opacity-70"
              >
                {launching ? (
                  <Loader2 className="h-5 w-5 animate-spin" />
                ) : (
                  <Play className="h-5 w-5 fill-current" />
                )}
                <span>{launching ? "LAUNCHING..." : "PLAY"}</span>
              </button>
            )}
            {heroRunning ? (
              <span className="inline-flex items-center justify-end gap-1.5 text-right text-[11px] font-medium text-emerald-700 dark:text-emerald-300">
                <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-emerald-400" />
                {heroRunningLabel} is running
                {heroRunning.pid ? ` · PID ${heroRunning.pid}` : ""} — click
                Stop to end the session
              </span>
            ) : (
              <span
                className={`text-right text-[11px] ${
                  activeAccount
                    ? "text-zinc-500 dark:text-zinc-400"
                    : "font-medium text-amber-700 dark:text-amber-300"
                }`}
              >
                {activeAccount
                  ? activeAccount.accountType === "microsoft"
                    ? "Authenticated Microsoft session"
                    : "Offline testing account"
                  : "No account linked — click the account pill to sign in before launching"}
              </span>
            )}
            {manifest && (
              <span className="text-right text-[11px] text-zinc-500 dark:text-zinc-400">
                Latest release: {manifest.latest.release}
              </span>
            )}
          </div>
        </div>

        {/* Live Launch / Download Progress (also shown while preparing without downloads) */}
        {(launching || downloadProgress) && (
          <div
            role="status"
            aria-live="polite"
            className="relative mt-6 rounded-2xl border border-accent/25 bg-surface-0/80 p-4 dark:bg-black/30"
          >
            <div className="flex flex-wrap items-center justify-between gap-3 text-xs">
              <div className="flex min-w-0 items-center gap-2">
                <Loader2 className="h-4 w-4 shrink-0 animate-spin text-accent" />
                <span className="shrink-0 font-semibold text-zinc-900 dark:text-zinc-100">
                  {downloadProgress
                    ? downloadProgress.operation
                    : `Launching ${launchLabel ?? "Minecraft"}…`}
                </span>
                <span className="truncate text-zinc-500 dark:text-zinc-400">
                  {downloadProgress
                    ? downloadProgress.currentFile
                    : "Resolving version, libraries and Java runtime…"}
                </span>
              </div>
              <div className="flex shrink-0 items-center gap-3">
                {downloadProgress && downloadProgress.totalFiles > 0 && (
                  <span className="font-mono text-zinc-700 dark:text-zinc-300">
                    {downloadProgress.completedFiles}/{downloadProgress.totalFiles} ({progressPct}%)
                  </span>
                )}
                {downloadProgress && downloadProgress.totalBytes > 0 && (
                  <span className="hidden font-mono text-zinc-500 dark:text-zinc-400 sm:inline">
                    {formatBytes(downloadProgress.downloadedBytes)} /{" "}
                    {formatBytes(downloadProgress.totalBytes)}
                  </span>
                )}
                {downloadProgress && (
                  <button
                    type="button"
                    onClick={onCancelDownload}
                    className="inline-flex items-center gap-1 rounded-lg border border-rose-500/30 bg-rose-500/10 px-2 py-1 text-[11px] font-medium text-rose-700 hover:bg-rose-500/20 dark:text-rose-300"
                  >
                    <X className="h-3 w-3" />
                    Cancel
                  </button>
                )}
              </div>
            </div>
            <div className="mt-2.5 h-2 w-full overflow-hidden rounded-full bg-zinc-200 dark:bg-white/[0.08]">
              <div
                className={`h-full rounded-full bg-accent transition-all duration-150 ${
                  downloadProgress ? "" : "w-1/3 animate-pulse"
                }`}
                style={downloadProgress ? { width: `${progressPct}%` } : undefined}
              />
            </div>
          </div>
        )}
      </section>

      {/* Launcher update notification */}
      {launcherUpdate && (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-accent/30 bg-accent/10 px-4 py-3 text-xs">
          <div className="flex items-center gap-2">
            <Bell className="h-4 w-4 text-accent" />
            <span className="text-zinc-800 dark:text-zinc-200">
              Launcher update available:{" "}
              <strong>v{launcherUpdate.latestVersion}</strong> (current v
              {launcherUpdate.currentVersion})
            </span>
          </div>
          <button
            type="button"
            onClick={() => {
              void openUrl(launcherUpdate.releaseUrl).catch(() => undefined);
            }}
            className="inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 font-semibold text-white"
          >
            <ExternalLink className="h-3.5 w-3.5" />
            View Release
          </button>
        </div>
      )}

      {/* Secondary Grid */}
      <div className="grid grid-cols-1 gap-4 lg:grid-cols-3">
        <section className="rounded-2xl border border-zinc-200/80 bg-surface-1 p-5 dark:border-white/[0.06] lg:col-span-2">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
              <Terminal className="h-4 w-4 text-accent" />
              Active &amp; Recent Sessions
            </div>
            <button
              type="button"
              onClick={() => onNavigate("instances")}
              className="text-xs font-medium text-accent hover:underline"
            >
              Manage Instances
            </button>
          </div>

          {runningGames.length > 0 && (
            <div className="mt-4 space-y-3">
              {runningGames.map((proc) => {
                const isRunning = proc.status.state === "running";
                const isCrashed = proc.status.state === "crashed";
                const showLogs = expandedRunId === proc.runId;

                return (
                  <div
                    key={proc.runId}
                    className="rounded-xl border border-zinc-200/70 bg-surface-0/60 p-3.5 dark:border-white/[0.06] dark:bg-white/[0.02]"
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex items-center gap-2 text-sm font-medium text-zinc-900 dark:text-zinc-100">
                        <span>{proc.versionId}</span>
                        <span
                          className={`rounded-md px-2 py-0.5 text-[10px] font-semibold uppercase ${
                            isRunning
                              ? "bg-emerald-500/15 text-emerald-400"
                              : isCrashed
                                ? "bg-rose-500/15 text-rose-400"
                                : "bg-zinc-500/15 text-zinc-400"
                          }`}
                        >
                          {isRunning
                            ? `Running${proc.pid ? ` · PID ${proc.pid}` : ""}`
                            : proc.status.state === "crashed"
                              ? `Crashed (${proc.status.exit_code})`
                              : proc.status.state === "exitedCleanly"
                                ? `Exited (${proc.status.exit_code})`
                                : "Terminated"}
                        </span>
                      </div>

                      <div className="flex items-center gap-2">
                        <button
                          type="button"
                          onClick={() =>
                            setExpandedRunId(showLogs ? null : proc.runId)
                          }
                          className="rounded-lg border border-zinc-200/80 px-2.5 py-1 text-xs text-zinc-700 hover:border-accent/40 dark:border-white/[0.08] dark:text-zinc-300"
                        >
                          {showLogs ? "Hide Logs" : `Logs (${proc.recentLogs.length})`}
                        </button>
                        {isRunning && (
                          <button
                            type="button"
                            onClick={() => onStopGame(proc.runId)}
                            className="inline-flex items-center gap-1 rounded-lg bg-rose-500/15 px-2.5 py-1 text-xs font-medium text-rose-400 hover:bg-rose-500/25"
                          >
                            <Square className="h-3 w-3 fill-current" />
                            Stop
                          </button>
                        )}
                      </div>
                    </div>

                    {showLogs && (
                      <pre className="mt-3 max-h-48 overflow-y-auto rounded-lg bg-black/50 p-3 font-mono text-[11px] leading-relaxed text-zinc-300">
                        {proc.recentLogs.length > 0
                          ? proc.recentLogs.slice(-80).join("\n")
                          : "Waiting for process output..."}
                      </pre>
                    )}
                  </div>
                );
              })}
            </div>
          )}

          <div className="mt-4">
            <div className="mb-2 flex items-center gap-2 text-xs font-medium text-zinc-500 dark:text-zinc-400">
              <Clock className="h-3.5 w-3.5" />
              Recently Played Instances
            </div>
            {recentInstances.length > 0 ? (
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                {recentInstances.slice(0, 4).map((inst) => {
                  const launchingThis =
                    launching && launchLabel === inst.name;
                  const runningThis = runningGames.find(
                    (p) =>
                      runInstances[p.runId] === inst.id &&
                      p.status.state === "running"
                  );
                  return (
                    <div
                      key={inst.id}
                      className={`flex items-center gap-2 rounded-xl border p-2.5 transition ${
                        selectedInstanceId === inst.id
                          ? "border-accent bg-accent/10"
                          : "border-zinc-200/70 bg-surface-0/60 hover:border-accent/40 dark:border-white/[0.06] dark:bg-white/[0.02]"
                      }`}
                    >
                      <button
                        type="button"
                        onClick={() => setSelectedInstanceId(inst.id)}
                        title={`Select ${inst.name}`}
                        className="flex min-w-0 flex-1 items-center gap-3 rounded-lg p-1 text-left"
                      >
                        {inst.icon &&
                        /^(https?:\/\/|data:image\/)/i.test(inst.icon.trim()) ? (
                          <img
                            src={inst.icon.trim()}
                            alt=""
                            className="h-9 w-9 shrink-0 rounded-xl bg-accent/15 object-cover"
                          />
                        ) : (
                          <span className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-accent/15 text-sm font-bold text-accent">
                            {inst.icon && inst.icon.length <= 2
                              ? inst.icon
                              : inst.name.slice(0, 1).toUpperCase()}
                          </span>
                        )}
                        <span className="min-w-0">
                          <span className="block truncate font-medium text-zinc-900 dark:text-zinc-100">
                            {inst.name}
                          </span>
                          <span className="mt-0.5 block truncate text-xs text-zinc-500 dark:text-zinc-400">
                            {inst.mcVersion} · {inst.modLoader} ·{" "}
                            {formatPlayed(inst.lastPlayedAt)}
                          </span>
                        </span>
                      </button>
                      {runningThis ? (
                        <button
                          type="button"
                          onClick={() => onStopGame(runningThis.runId)}
                          title={`Stop ${inst.name}`}
                          aria-label={`Stop ${inst.name}`}
                          className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-rose-500/15 text-rose-600 transition hover:bg-rose-500 hover:text-white dark:text-rose-400"
                        >
                          <Square className="h-3.5 w-3.5 fill-current" />
                        </button>
                      ) : (
                        <button
                          type="button"
                          disabled={launching}
                          onClick={() => onLaunchInstance(inst.id)}
                          title={`Launch ${inst.name}`}
                          aria-label={`Launch ${inst.name}`}
                          className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-accent/15 text-accent transition hover:bg-accent hover:text-white disabled:cursor-wait disabled:opacity-50"
                        >
                          {launchingThis ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <Play className="h-3.5 w-3.5 fill-current" />
                          )}
                        </button>
                      )}
                    </div>
                  );
                })}
              </div>
            ) : (
              <div className="rounded-xl border border-dashed border-zinc-300/80 p-6 text-center dark:border-white/[0.08]">
                <p className="text-sm font-medium text-zinc-700 dark:text-zinc-300">
                  No custom instances created yet
                </p>
                <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
                  Launch Quick Vanilla above or create an isolated Fabric/Forge/NeoForge/Quilt instance.
                </p>
              </div>
            )}
          </div>
        </section>

        <section className="flex flex-col gap-4 rounded-2xl border border-zinc-200/80 bg-surface-1 p-5 dark:border-white/[0.06]">
          <div className="flex items-center gap-2 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
            <Bell className="h-4 w-4 text-accent" />
            System &amp; Storage
          </div>

          <div className="space-y-2.5 text-xs">
            <div className="flex items-center justify-between rounded-xl bg-surface-0/70 px-3 py-2.5 dark:bg-white/[0.03]">
              <span className="flex items-center gap-2 text-zinc-500 dark:text-zinc-400">
                <Cpu className="h-3.5 w-3.5" />
                Host System
              </span>
              <span className="font-medium text-zinc-800 dark:text-zinc-200">
                {bootstrap.system.osName} ({bootstrap.system.arch})
              </span>
            </div>

            <div className="flex items-center justify-between rounded-xl bg-surface-0/70 px-3 py-2.5 dark:bg-white/[0.03]">
              <span className="flex items-center gap-2 text-zinc-500 dark:text-zinc-400">
                <HardDrive className="h-3.5 w-3.5" />
                RAM / Managed
              </span>
              <span className="font-medium text-zinc-800 dark:text-zinc-200">
                {(bootstrap.system.totalMemoryMb / 1024).toFixed(1)} GB ·{" "}
                {formatBytes(bootstrap.storage.totalManagedBytes)}
              </span>
            </div>

            <div className="flex items-center justify-between rounded-xl bg-surface-0/70 px-3 py-2.5 dark:bg-white/[0.03]">
              <span className="flex items-center gap-2 text-zinc-500 dark:text-zinc-400">
                <ShieldCheck className="h-3.5 w-3.5" />
                Account
              </span>
              <span className="font-medium text-zinc-800 dark:text-zinc-200">
                {activeAccount
                  ? activeAccount.accountType === "microsoft"
                    ? "Microsoft (Verified)"
                    : "Offline (Testing Only)"
                  : "Not signed in"}
              </span>
            </div>
          </div>

          <button
            type="button"
            onClick={() => onOpenDir("data")}
            className="mt-auto flex items-center justify-center gap-2 rounded-xl border border-zinc-200/80 px-3 py-2 text-xs font-medium text-zinc-700 transition hover:border-accent/40 hover:text-zinc-900 dark:border-white/[0.08] dark:text-zinc-300 dark:hover:text-white"
          >
            <FolderOpen className="h-3.5 w-3.5" />
            Open Launcher Data Folder
          </button>
        </section>
      </div>
    </div>
  );
}
