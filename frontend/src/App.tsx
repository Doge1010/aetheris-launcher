import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { AlertTriangle, Loader2, RefreshCw, X } from "lucide-react";
import launcherIcon from "./assets/aetheris-icon.png";
import { AccountModal } from "./components/AccountModal";
import { NAV_ITEMS, Sidebar } from "./components/Sidebar";
import { useTheme } from "./hooks/useTheme";
import { HomePage } from "./pages/HomePage";
import { InstancesPage, warmInstanceDetailsCache } from "./pages/InstancesPage";
import { ModpacksPage } from "./pages/ModpacksPage";
import { ModsPage } from "./pages/ModsPage";
import { ServersPage } from "./pages/ServersPage";
import { SettingsPage } from "./pages/SettingsPage";
import {
  type IpcError,
  isTauriRuntime,
  launcherApi,
} from "./services/launcherApi";
import type {
  AppSettings,
  DirectoryTarget,
  DownloadProgress,
  GameEvent,
  GameProcessSummary,
  InstanceFocusRequest,
  LauncherBootstrap,
  NavFocus,
  NavRoute,
  VersionManifestV2,
} from "./types/launcher";

/** Minimum time the startup splash stays on screen (milliseconds). */
const SPLASH_MIN_MS = 2600;

/** What the launcher is currently preparing before a game process exists. */
type LaunchTarget =
  | { kind: "instance"; instanceId: string; label: string }
  | { kind: "server"; serverId: string; instanceId: string; label: string }
  | { kind: "vanilla"; label: string };

export function App() {
  const [route, setRoute] = useState<NavRoute>("home");
  const [bootstrap, setBootstrap] = useState<LauncherBootstrap | null>(null);
  const [manifest, setManifest] = useState<VersionManifestV2 | null>(null);
  const [loadingManifest, setLoadingManifest] = useState(false);
  const [downloadProgress, setDownloadProgress] =
    useState<DownloadProgress | null>(null);
  const [launchTarget, setLaunchTarget] = useState<LaunchTarget | null>(null);
  const [runningGames, setRunningGames] = useState<GameProcessSummary[]>([]);
  // Maps a running process (runId) to the instance it was launched from where known.
  const [runInstances, setRunInstances] = useState<Record<string, string>>({});
  const [instanceFocus, setInstanceFocus] =
    useState<InstanceFocusRequest | null>(null);
  const [modsFocusInstanceId, setModsFocusInstanceId] = useState<string | null>(
    null
  );
  const [showAccounts, setShowAccounts] = useState(false);
  const [error, setError] = useState<IpcError | null>(null);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  // Keep the branded splash up for a short minimum even when the Rust engine
  // answers instantly, so startup reads as a deliberate screen instead of a flash.
  const [splashElapsed, setSplashElapsed] = useState(false);

  useEffect(() => {
    const timer = window.setTimeout(() => setSplashElapsed(true), SPLASH_MIN_MS);
    return () => window.clearTimeout(timer);
  }, []);

  useTheme(bootstrap?.settings.theme);

  const launching = launchTarget !== null;
  // Synchronous guard so two clicks in the same tick can't start two launches
  // before React re-renders the disabled buttons.
  const launchInFlightRef = useRef(false);
  const launchingInstanceId =
    launchTarget && launchTarget.kind !== "vanilla"
      ? launchTarget.instanceId
      : null;
  const launchingServerId =
    launchTarget?.kind === "server" ? launchTarget.serverId : null;

  const loadManifest = useCallback(async (forceRefresh = false) => {
    setLoadingManifest(true);
    try {
      const m = await launcherApi.fetchVersionManifest(forceRefresh);
      setManifest(m);
    } catch (err) {
      setError(err as IpcError);
    } finally {
      setLoadingManifest(false);
    }
  }, []);

  const loadBootstrap = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const data = await launcherApi.bootstrap();
      setBootstrap(data);
      setRunningGames(data.runningGames);
      // Best-effort mapping for sessions that were already running before the UI opened.
      const map: Record<string, string> = {};
      for (const proc of data.runningGames) {
        const match = data.instances.find((i) => i.name === proc.versionId);
        if (match) map[proc.runId] = match.id;
      }
      setRunInstances(map);
      void loadManifest(false);
      // Modpack logos for instances installed before icon resolution existed
      // (or whose lookup failed at install time) are filled in after the UI is
      // already visible; patch them in as soon as the backend responds.
      void launcherApi
        .resolveInstanceIcons()
        .then((updates) => {
          if (updates.length === 0) return;
          const byId = new Map(updates.map((u) => [u.instanceId, u.icon]));
          setBootstrap((prev) =>
            prev
              ? {
                  ...prev,
                  instances: prev.instances.map((inst) => {
                    const icon = byId.get(inst.id);
                    return icon ? { ...inst, icon } : inst;
                  }),
                }
              : prev
          );
        })
        .catch(() => undefined);
    } catch (err) {
      setError(err as IpcError);
    } finally {
      setLoading(false);
    }
  }, [loadManifest]);

  useEffect(() => {
    loadBootstrap();
  }, [loadBootstrap]);

  // Warm each instance's cached Mods-tab list + thumbnails once per run so the
  // real mod count shows immediately the first time an instance is opened.
  const bootstrapInstances = bootstrap?.instances;
  useEffect(() => {
    if (!bootstrapInstances || bootstrapInstances.length === 0) return;
    warmInstanceDetailsCache(bootstrapInstances);
  }, [bootstrapInstances]);

  useEffect(() => {
    if (!isTauriRuntime()) return;

    const unlistenProgress = listen<DownloadProgress>(
      "download-progress",
      (event) => {
        setDownloadProgress(event.payload);
      }
    );

    // The Rust progress bridge sends this when the command that produced the
    // progress events finishes (or fails), so the banner never stays stuck at
    // 100% after the operation is over.
    const unlistenProgressEnd = listen<string>(
      "download-progress-end",
      (event) => {
        const endedOperation = event.payload;
        setDownloadProgress((current) =>
          current && (!endedOperation || current.operation === endedOperation)
            ? null
            : current
        );
      }
    );

    const unlistenGame = listen<GameEvent>("game-event", (event) => {
      const payload = event.payload;
      if (payload.kind === "status") {
        setRunningGames((prev) => {
          const idx = prev.findIndex((p) => p.runId === payload.runId);
          if (idx === -1) return [payload, ...prev];
          const next = [...prev];
          next[idx] = payload;
          return next;
        });
      } else if (payload.kind === "log") {
        setRunningGames((prev) =>
          prev.map((proc) =>
            proc.runId === payload.runId
              ? {
                  ...proc,
                  recentLogs: [...proc.recentLogs.slice(-499), payload.line],
                }
              : proc
          )
        );
      }
    });

    return () => {
      void unlistenProgress.then((fn) => fn());
      void unlistenProgressEnd.then((fn) => fn());
      void unlistenGame.then((fn) => fn());
    };
  }, []);

  const reportError = useCallback((msg: string) => {
    setError({ message: msg });
  }, []);

  const clearDownloadProgress = useCallback(() => {
    setDownloadProgress(null);
  }, []);

  /** Plain navigation from the sidebar: clears any pending deep-link focus. */
  const selectRoute = useCallback(
    (next: NavRoute) => {
      setInstanceFocus(null);
      setModsFocusInstanceId(null);
      setRoute(next);
    },
    []
  );

  /** Navigation with an optional focus target (e.g. open an instance on its Updates tab). */
  const navigate = useCallback((next: NavRoute, focus?: NavFocus) => {
    setInstanceFocus(
      next === "instances" && focus?.instanceId
        ? { instanceId: focus.instanceId, tab: focus.tab, nonce: Date.now() }
        : null
    );
    setModsFocusInstanceId(
      next === "mods" ? (focus?.instanceId ?? null) : null
    );
    setRoute(next);
  }, []);

  // Ctrl+1..6 / Cmd+1..6 jump between the primary pages; Ctrl+B / Cmd+B
  // collapses or expands the sidebar.
  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      if (!(e.ctrlKey || e.metaKey) || e.altKey || e.shiftKey) return;
      if (showAccounts) return;
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable)
      ) {
        return;
      }
      if (e.key.toLowerCase() === "b") {
        e.preventDefault();
        void handleToggleCompact();
        return;
      }
      const index = Number(e.key) - 1;
      if (!Number.isInteger(index) || index < 0 || index >= NAV_ITEMS.length) {
        return;
      }
      e.preventDefault();
      selectRoute(NAV_ITEMS[index].id);
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [selectRoute, showAccounts, handleToggleCompact]);

  async function refreshInstances() {
    const list = await launcherApi.listInstances();
    setBootstrap((prev) => (prev ? { ...prev, instances: list } : prev));
  }

  async function refreshServers() {
    const list = await launcherApi.listServers();
    setBootstrap((prev) => (prev ? { ...prev, servers: list } : prev));
  }

  async function handleUpdateSettings(next: AppSettings) {
    setSaving(true);
    setError(null);
    try {
      const persisted = await launcherApi.updateSettings(next);
      setBootstrap((prev) => (prev ? { ...prev, settings: persisted } : prev));
    } catch (err) {
      setError(err as IpcError);
    } finally {
      setSaving(false);
    }
  }

  /** Persists the Microsoft Entra client ID pasted in the accounts modal. */
  async function handleSaveMicrosoftClientId(clientId: string) {
    if (!bootstrap) return;
    const next: AppSettings = {
      ...bootstrap.settings,
      integrations: {
        ...bootstrap.settings.integrations,
        microsoftClientId: clientId,
      },
    };
    const persisted = await launcherApi.updateSettings(next);
    setBootstrap((prev) => (prev ? { ...prev, settings: persisted } : prev));
  }

  async function handleResetSettings() {
    setSaving(true);
    setError(null);
    try {
      const persisted = await launcherApi.resetSettings();
      setBootstrap((prev) => (prev ? { ...prev, settings: persisted } : prev));
    } catch (err) {
      setError(err as IpcError);
    } finally {
      setSaving(false);
    }
  }

  async function handleToggleCompact() {
    if (!bootstrap) return;
    await handleUpdateSettings({
      ...bootstrap.settings,
      general: {
        ...bootstrap.settings.general,
        sidebarCompact: !bootstrap.settings.general.sidebarCompact,
      },
    });
  }

  function recordLaunchedProcess(proc: GameProcessSummary, instanceId?: string) {
    if (instanceId) {
      setRunInstances((prev) => ({ ...prev, [proc.runId]: instanceId }));
    }
    setRunningGames((prev) => [
      proc,
      ...prev.filter((p) => p.runId !== proc.runId),
    ]);
  }

  async function handleLaunchInstance(instanceId: string) {
    if (launching || launchInFlightRef.current) return;
    launchInFlightRef.current = true;
    const inst = bootstrap?.instances.find((i) => i.id === instanceId);
    setLaunchTarget({
      kind: "instance",
      instanceId,
      label: inst?.name ?? "instance",
    });
    setError(null);
    setDownloadProgress(null);
    try {
      const proc = await launcherApi.launchInstance(instanceId);
      recordLaunchedProcess(proc, instanceId);
      // Show the running session panel once the game is actually starting.
      setInstanceFocus(null);
      setRoute("home");
    } catch (err) {
      setError(err as IpcError);
    } finally {
      launchInFlightRef.current = false;
      setLaunchTarget(null);
      setDownloadProgress(null);
    }
  }

  async function handleLaunchServer(
    serverId: string,
    instanceId: string,
    address: string
  ) {
    if (launching || launchInFlightRef.current) return;
    launchInFlightRef.current = true;
    const srv = bootstrap?.servers.find((s) => s.id === serverId);
    setLaunchTarget({
      kind: "server",
      serverId,
      instanceId,
      label: srv ? `${srv.name} (${address})` : address,
    });
    setError(null);
    setDownloadProgress(null);
    try {
      const proc = await launcherApi.launchServer(serverId, instanceId, address);
      recordLaunchedProcess(proc, instanceId);
      setInstanceFocus(null);
      setRoute("home");
      void refreshServers().catch(() => undefined);
    } catch (err) {
      setError(err as IpcError);
    } finally {
      launchInFlightRef.current = false;
      setLaunchTarget(null);
      setDownloadProgress(null);
    }
  }

  async function handleLaunchVanilla(versionId: string, offlineName: string) {
    if (launching || launchInFlightRef.current) return;
    launchInFlightRef.current = true;
    setLaunchTarget({ kind: "vanilla", label: `Minecraft ${versionId}` });
    setError(null);
    setDownloadProgress(null);
    try {
      const proc = await launcherApi.launchVanillaGame(versionId, offlineName);
      recordLaunchedProcess(proc);
    } catch (err) {
      setError(err as IpcError);
    } finally {
      launchInFlightRef.current = false;
      setLaunchTarget(null);
      setDownloadProgress(null);
    }
  }

  async function handleCancelDownload() {
    try {
      await launcherApi.cancelActiveDownload();
    } catch (err) {
      setError(err as IpcError);
    }
  }

  async function handleStopGame(runId: string) {
    try {
      await launcherApi.stopRunningGame(runId);
    } catch (err) {
      setError(err as IpcError);
    }
  }

  async function handleRefreshJava() {
    try {
      const javas = await launcherApi.detectJava();
      setBootstrap((prev) =>
        prev ? { ...prev, javaInstallations: javas } : prev
      );
    } catch (err) {
      setError(err as IpcError);
    }
  }

  async function handleInstallJava(major: number) {
    setError(null);
    try {
      await launcherApi.installJavaRuntime(major);
      await handleRefreshJava();
    } catch (err) {
      setError(err as IpcError);
    }
  }

  async function handleOpenDir(target: DirectoryTarget) {
    try {
      await launcherApi.openDirectory(target);
    } catch (err) {
      setError(err as IpcError);
    }
  }

  if (!splashElapsed || (loading && !bootstrap)) {
    return (
      <div className="flex h-screen w-screen flex-col items-center justify-center gap-5 bg-surface-0">
        <div className="splash-in flex flex-col items-center gap-5">
          <img
            src={launcherIcon}
            alt=""
            className="h-20 w-20 rounded-2xl shadow-xl shadow-accent/20"
          />
          <div className="text-center">
            <div className="text-lg font-semibold tracking-tight text-zinc-900 dark:text-white">
              Aetheris Launcher
            </div>
            <div className="mt-1.5 flex items-center justify-center gap-2 text-xs text-zinc-500 dark:text-zinc-400">
              <Loader2 className="h-3.5 w-3.5 animate-spin text-accent" />
              Starting launcher engine…
            </div>
          </div>
          <div className="h-1 w-40 overflow-hidden rounded-full bg-zinc-200 dark:bg-white/10">
            <div className="splash-bar h-full w-1/3 rounded-full bg-accent" />
          </div>
        </div>
      </div>
    );
  }

  if (!bootstrap) {
    return (
      <div className="flex h-screen w-screen items-center justify-center bg-surface-0 p-6">
        <div className="max-w-md rounded-2xl border border-rose-500/30 bg-surface-1 p-6 text-center">
          <AlertTriangle className="mx-auto h-8 w-8 text-rose-400" />
          <h1 className="mt-3 text-base font-semibold text-zinc-900 dark:text-white">
            Backend Connection Unavailable
          </h1>
          <p className="mt-2 text-xs text-zinc-500 dark:text-zinc-400">
            {error?.message ?? "Unable to initialize Aetheris Rust backend."}
          </p>
          <button
            type="button"
            onClick={loadBootstrap}
            className="mt-4 inline-flex items-center gap-2 rounded-xl bg-accent px-4 py-2 text-xs font-semibold text-white"
          >
            <RefreshCw className="h-3.5 w-3.5" />
            Retry
          </button>
        </div>
      </div>
    );
  }

  const runningCount = runningGames.filter(
    (g) => g.status.state === "running"
  ).length;
  const launchPct =
    downloadProgress && downloadProgress.totalFiles > 0
      ? Math.min(
          100,
          Math.round(
            (downloadProgress.completedFiles / downloadProgress.totalFiles) *
              100
          )
        )
      : 0;

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-surface-0 text-zinc-900 dark:text-zinc-100">
      <Sidebar
        activeRoute={route}
        onSelectRoute={selectRoute}
        compact={bootstrap.settings.general.sidebarCompact}
        onToggleCompact={handleToggleCompact}
        version={bootstrap.appVersion}
        runningCount={runningCount}
        launching={launching}
        launchingLabel={launchTarget?.label ?? null}
        accounts={bootstrap.accounts}
        onOpenAccounts={() => setShowAccounts(true)}
      />

      <main className="relative flex-1 overflow-y-auto">
        {error && (
          <div className="mx-6 mt-4 flex items-start justify-between gap-3 rounded-xl border border-rose-500/30 bg-rose-500/10 px-4 py-2.5 text-xs text-rose-700 dark:text-rose-300">
            <span className="min-w-0 break-words">{error.message}</span>
            <button
              type="button"
              onClick={() => setError(null)}
              className="shrink-0 font-semibold hover:underline"
            >
              Dismiss
            </button>
          </div>
        )}

        {/* Global launch feedback so a launch is visible on every page except Home
            (which renders its own richer launch panel inside the hero). */}
        {launchTarget && route !== "home" && (
          <div
            role="status"
            aria-live="polite"
            className="mx-6 mt-4 rounded-xl border border-accent/30 bg-accent/10 px-4 py-3 text-xs"
          >
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex min-w-0 flex-1 items-center gap-2">
                <Loader2 className="h-4 w-4 shrink-0 animate-spin text-accent" />
                <span className="shrink-0 font-semibold text-zinc-900 dark:text-zinc-100">
                  Launching {launchTarget.label}…
                </span>
                <span className="truncate text-zinc-600 dark:text-zinc-300">
                  {downloadProgress
                    ? `${downloadProgress.operation}${
                        downloadProgress.currentFile
                          ? ` · ${downloadProgress.currentFile}`
                          : ""
                      }`
                    : "Preparing game files and Java runtime — the first launch can take a minute."}
                </span>
              </div>
              <div className="flex shrink-0 items-center gap-3">
                {downloadProgress && downloadProgress.totalFiles > 0 && (
                  <span className="font-mono text-zinc-700 dark:text-zinc-300">
                    {downloadProgress.completedFiles}/
                    {downloadProgress.totalFiles} ({launchPct}%)
                  </span>
                )}
                {downloadProgress && (
                  <button
                    type="button"
                    onClick={handleCancelDownload}
                    className="inline-flex items-center gap-1 rounded-lg border border-rose-500/30 bg-rose-500/10 px-2 py-1 text-[11px] font-medium text-rose-700 hover:bg-rose-500/20 dark:text-rose-300"
                  >
                    <X className="h-3 w-3" />
                    Cancel
                  </button>
                )}
              </div>
            </div>
            {downloadProgress && (
              <div className="mt-2.5 h-1.5 w-full overflow-hidden rounded-full bg-zinc-200 dark:bg-white/[0.08]">
                <div
                  className="h-full rounded-full bg-accent transition-all duration-150"
                  style={{ width: `${launchPct}%` }}
                />
              </div>
            )}
          </div>
        )}

        {route === "home" && (
          <HomePage
            bootstrap={bootstrap}
            manifest={manifest}
            loadingManifest={loadingManifest}
            downloadProgress={downloadProgress}
            launching={launching}
            launchLabel={launchTarget?.label ?? null}
            runningGames={runningGames}
            runInstances={runInstances}
            onOpenAccounts={() => setShowAccounts(true)}
            onRefreshManifest={() => loadManifest(true)}
            onLaunchInstance={handleLaunchInstance}
            onLaunchVanilla={handleLaunchVanilla}
            onCancelDownload={handleCancelDownload}
            onStopGame={handleStopGame}
            onNavigate={navigate}
            onOpenDir={handleOpenDir}
          />
        )}

        {route === "instances" && (
          <InstancesPage
            instances={bootstrap.instances}
            defaultVersion={bootstrap.settings.minecraft.defaultVersion}
            launching={launching}
            launchingInstanceId={launchingInstanceId}
            downloadProgress={downloadProgress}
            runningGames={runningGames}
            runInstances={runInstances}
            focusRequest={instanceFocus}
            onRefreshInstances={refreshInstances}
            onLaunchInstance={handleLaunchInstance}
            onStopGame={handleStopGame}
            onCancelDownload={handleCancelDownload}
            onNavigate={navigate}
            onError={reportError}
          />
        )}

        {route === "modpacks" && (
          <ModpacksPage
            instances={bootstrap.instances}
            downloadProgress={downloadProgress}
            onInstalled={refreshInstances}
            onNavigate={navigate}
            onError={reportError}
            onCancelDownload={handleCancelDownload}
            onClearDownloadProgress={clearDownloadProgress}
          />
        )}

        {route === "mods" && (
          <ModsPage
            instances={bootstrap.instances}
            defaultVersion={bootstrap.settings.minecraft.defaultVersion}
            initialInstanceId={modsFocusInstanceId}
            onNavigate={navigate}
            onError={reportError}
          />
        )}

        {route === "servers" && (
          <ServersPage
            servers={bootstrap.servers}
            instances={bootstrap.instances}
            launching={launching}
            launchingServerId={launchingServerId}
            onJoinServer={handleLaunchServer}
            onNavigate={navigate}
            onRefresh={refreshServers}
            onError={reportError}
          />
        )}

        {route === "settings" && (
          <SettingsPage
            appVersion={bootstrap.appVersion}
            settings={bootstrap.settings}
            system={bootstrap.system}
            storage={bootstrap.storage}
            instances={bootstrap.instances}
            javaInstallations={bootstrap.javaInstallations}
            saving={saving}
            onSave={handleUpdateSettings}
            onReset={handleResetSettings}
            onRefreshJava={handleRefreshJava}
            onInstallJava={handleInstallJava}
            onOpenDir={handleOpenDir}
          />
        )}
      </main>

      {showAccounts && (
        <AccountModal
          accounts={bootstrap.accounts}
          onSaveMicrosoftClientId={handleSaveMicrosoftClientId}
          onClose={() => setShowAccounts(false)}
          onUpdated={(accounts) =>
            setBootstrap((prev) => (prev ? { ...prev, accounts } : prev))
          }
          onError={reportError}
        />
      )}
    </div>
  );
}

export default App;
