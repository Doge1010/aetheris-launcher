import { useCallback, useEffect, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { openUrl } from "@tauri-apps/plugin-opener";
import {
  Check,
  Download,
  ExternalLink,
  FolderOpen,
  Layers,
  Puzzle,
  Search,
  Sparkles,
  Trash2,
  Upload,
} from "lucide-react";
import { ModIcon } from "../components/ModIcon";
import { launcherApi } from "../services/launcherApi";
import type {
  InstalledModInfo,
  InstanceSummary,
  ModInstallOutcome,
  ModLoader,
  ModSearchFilterSource,
  ModSearchResult,
  ModSortBy,
  ModVersionInfo,
  NavFocus,
  NavRoute,
} from "../types/launcher";

interface ModsPageProps {
  instances: InstanceSummary[];
  defaultVersion: string;
  /** Pre-selects this instance when arriving from the Instances page. */
  initialInstanceId?: string | null;
  onNavigate: (route: NavRoute, focus?: NavFocus) => void;
  onError: (msg: string) => void;
}

const LOADERS: ModLoader[] = ["vanilla", "fabric", "forge", "neoforge", "quilt"];

const INPUT =
  "rounded-xl border border-zinc-200/80 bg-surface-1 px-3 py-2 text-xs outline-none focus:border-accent dark:border-white/[0.08]";

function formatDownloads(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return `${n}`;
}

export function ModsPage({
  instances,
  defaultVersion,
  initialInstanceId,
  onNavigate,
  onError,
}: ModsPageProps) {
  const [targetInstanceId, setTargetInstanceId] = useState(
    initialInstanceId ?? instances[0]?.id ?? ""
  );
  const [query, setQuery] = useState("");
  const [mcVersion, setMcVersion] = useState(
    instances[0]?.mcVersion ?? defaultVersion
  );
  const [loader, setLoader] = useState<ModLoader>("fabric");
  const [source, setSource] = useState<ModSearchFilterSource>("all");
  const [sort, setSort] = useState<ModSortBy>("downloads");
  const [results, setResults] = useState<ModSearchResult[]>([]);
  const [searching, setSearching] = useState(false);
  const [selectedMod, setSelectedMod] = useState<ModSearchResult | null>(null);
  const [versions, setVersions] = useState<ModVersionInfo[]>([]);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [outcome, setOutcome] = useState<ModInstallOutcome | null>(null);
  const [installedMods, setInstalledMods] = useState<InstalledModInfo[]>([]);
  const [installedIcons, setInstalledIcons] = useState<Record<string, string>>({});
  const [localJarPath, setLocalJarPath] = useState("");
  const [confirmRemove, setConfirmRemove] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const targetInstance =
    instances.find((i) => i.id === targetInstanceId) ?? instances[0] ?? null;

  // Sync search filters to the chosen target instance.
  useEffect(() => {
    if (!targetInstance) return;
    setMcVersion(targetInstance.mcVersion);
    setLoader(targetInstance.modLoader);
  }, [targetInstance]);

  const loadInstalled = useCallback(async () => {
    if (!targetInstance) {
      setInstalledMods([]);
      return;
    }
    try {
      const list = await launcherApi.listInstalledMods(targetInstance.id);
      setInstalledMods(list);
    } catch (err) {
      onError((err as { message: string }).message);
    }
  }, [targetInstance, onError]);

  useEffect(() => {
    void loadInstalled();
  }, [loadInstalled]);

  // Resolve thumbnails for the installed mods list (cosmetic; failures fall back).
  const installedKey = installedMods.map((m) => m.fileName).join("|");
  useEffect(() => {
    setInstalledIcons({});
    if (!targetInstance || !installedKey) return;
    let cancelled = false;
    launcherApi
      .listModIcons(targetInstance.id)
      .then((icons) => {
        if (!cancelled) setInstalledIcons(icons);
      })
      .catch(() => undefined);
    return () => {
      cancelled = true;
    };
  }, [targetInstance?.id, installedKey]);

  // Drag-and-drop local .jar files straight into the target instance.
  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;
    void getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type !== "drop" || !targetInstance) return;
        const jars = event.payload.paths.filter((p) =>
          p.toLowerCase().endsWith(".jar")
        );
        if (jars.length === 0) return;
        void (async () => {
          try {
            const names: string[] = [];
            for (const jar of jars) {
              const info = await launcherApi.importLocalMod(targetInstance.id, jar);
              names.push(info.name);
            }
            setStatusMsg(`Imported local mod(s): ${names.join(", ")}`);
            await loadInstalled();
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
  }, [targetInstance, loadInstalled, onError]);

  async function handleSearch(e?: React.FormEvent) {
    e?.preventDefault();
    setSearching(true);
    setStatusMsg(null);
    try {
      const hits = await launcherApi.searchMods({
        query: query.trim(),
        mcVersion: mcVersion.trim() || null,
        loader: loader === "vanilla" ? null : loader,
        sort,
        source,
        projectType: "mod",
        offset: 0,
        limit: 24,
      });
      setResults(hits);
    } catch (err) {
      onError((err as { message: string }).message);
    } finally {
      setSearching(false);
    }
  }

  async function handleInspectVersions(mod: ModSearchResult) {
    setSelectedMod(mod);
    setVersions([]);
    try {
      const list = await launcherApi.listModVersions(
        mod.source,
        mod.id,
        mcVersion.trim() || undefined,
        loader === "vanilla" ? undefined : loader
      );
      setVersions(list);
    } catch (err) {
      onError((err as { message: string }).message);
    }
  }

  async function handleInstall(ver: ModVersionInfo) {
    if (!targetInstance) {
      onError("Create an instance first before installing mods.");
      return;
    }
    setBusy(true);
    setOutcome(null);
    try {
      const res = await launcherApi.installMod(targetInstance.id, ver);
      setOutcome(res);
      setStatusMsg(
        `Installed ${res.installedFiles.join(", ")}${
          res.resolvedDependencies.length > 0
            ? ` + dependencies: ${res.resolvedDependencies.join(", ")}`
            : ""
        }`
      );
      await loadInstalled();
    } catch (err) {
      onError((err as { message: string }).message);
    } finally {
      setBusy(false);
    }
  }

  async function handleImportLocal() {
    if (!targetInstance || !localJarPath.trim()) return;
    setBusy(true);
    try {
      const info = await launcherApi.importLocalMod(
        targetInstance.id,
        localJarPath.trim()
      );
      setLocalJarPath("");
      setStatusMsg(`Imported ${info.name}`);
      await loadInstalled();
    } catch (err) {
      onError((err as { message: string }).message);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex h-full flex-col gap-5 p-6 md:p-8">
      <header className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-semibold tracking-tight text-zinc-900 dark:text-white">
            Mod Browser
          </h1>
          <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
            Unified search across Modrinth &amp; CurseForge with automatic dependency resolution
          </p>
        </div>

        <select
          value={targetInstance?.id ?? ""}
          onChange={(e) => setTargetInstanceId(e.target.value)}
          className={INPUT}
        >
          {instances.length === 0 ? (
            <option value="">No instance selected</option>
          ) : (
            instances.map((i) => (
              <option key={i.id} value={i.id}>
                Target: {i.name} ({i.mcVersion} · {i.modLoader})
              </option>
            ))
          )}
        </select>
      </header>

      <form onSubmit={handleSearch} className="flex flex-wrap gap-2.5">
        <div className="relative min-w-[220px] flex-1">
          <Search className="absolute left-3 top-2.5 h-4 w-4 text-zinc-400" />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search mods (Sodium, Iris, JEI, Create...)"
            className="w-full rounded-xl border border-zinc-200/80 bg-surface-1 py-2 pl-9 pr-3 text-xs outline-none focus:border-accent dark:border-white/[0.08]"
          />
        </div>
        <input
          type="text"
          value={mcVersion}
          onChange={(e) => setMcVersion(e.target.value)}
          placeholder="MC version"
          title="Filter by Minecraft version"
          className={`${INPUT} w-28`}
        />
        <select
          value={loader}
          onChange={(e) => setLoader(e.target.value as ModLoader)}
          title="Filter by mod loader"
          className={`${INPUT} capitalize`}
        >
          {LOADERS.map((l) => (
            <option key={l} value={l}>
              {l}
            </option>
          ))}
        </select>
        <select
          value={source}
          onChange={(e) => setSource(e.target.value as ModSearchFilterSource)}
          className={INPUT}
        >
          <option value="all">Modrinth + CurseForge</option>
          <option value="modrinth">Modrinth Only</option>
          <option value="curseforge">CurseForge Only</option>
        </select>
        <select
          value={sort}
          onChange={(e) => setSort(e.target.value as ModSortBy)}
          className={INPUT}
        >
          <option value="downloads">Most Downloaded</option>
          <option value="relevance">Relevance</option>
          <option value="updated">Recently Updated</option>
        </select>
        <button
          type="submit"
          disabled={searching}
          className="inline-flex items-center gap-1.5 rounded-xl bg-accent px-5 py-2 text-xs font-semibold text-white"
        >
          <Search className="h-3.5 w-3.5" />
          {searching ? "Searching..." : "Search"}
        </button>
      </form>

      {statusMsg && (
        <div className="flex items-start gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-4 py-2.5 text-xs text-emerald-700 dark:text-emerald-300">
          <Sparkles className="mt-0.5 h-4 w-4 shrink-0" />
          <div className="space-y-1">
            <div>{statusMsg}</div>
            {outcome && outcome.warnings.length > 0 && (
              <ul className="list-disc pl-4 text-amber-700 dark:text-amber-300">
                {outcome.warnings.map((w) => (
                  <li key={w}>{w}</li>
                ))}
              </ul>
            )}
            {outcome && outcome.externalLinks.length > 0 && (
              <div className="text-zinc-700 dark:text-zinc-300">
                Manual download required for project(s):{" "}
                {outcome.externalLinks.join(", ")} — search them above to open their page.
              </div>
            )}
          </div>
        </div>
      )}

      <div className="grid grid-cols-1 gap-4 lg:grid-cols-3">
        {/* Search results */}
        <div className="space-y-2.5 lg:col-span-2">
          {results.length === 0 ? (
            <div className="rounded-2xl border border-dashed border-zinc-300/70 p-8 text-center text-xs text-zinc-500 dark:border-white/[0.08]">
              Search Modrinth and CurseForge for mods compatible with your target instance.
            </div>
          ) : (
            results.map((mod) => (
              <div
                key={`${mod.source}:${mod.id}`}
                className={`flex items-center justify-between gap-4 rounded-2xl border bg-surface-1 p-4 dark:bg-surface-1 ${
                  selectedMod?.id === mod.id && selectedMod.source === mod.source
                    ? "border-accent/60"
                    : "border-zinc-200/80 dark:border-white/[0.06]"
                }`}
              >
                <div className="flex min-w-0 items-center gap-3">
                  {mod.iconUrl ? (
                    <img
                      src={mod.iconUrl}
                      alt=""
                      className="h-11 w-11 shrink-0 rounded-xl object-cover"
                    />
                  ) : (
                    <span className="flex h-11 w-11 shrink-0 items-center justify-center rounded-xl bg-accent/15 text-sm font-bold text-accent">
                      {mod.title.slice(0, 1).toUpperCase()}
                    </span>
                  )}
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="truncate text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                        {mod.title}
                      </span>
                      <span className="rounded-md bg-accent/15 px-1.5 py-0.5 text-[10px] font-semibold uppercase text-accent">
                        {mod.source}
                      </span>
                      {mod.author && (
                        <span className="text-[11px] text-zinc-500">
                          by {mod.author}
                        </span>
                      )}
                    </div>
                    <p className="mt-0.5 line-clamp-2 text-xs text-zinc-500 dark:text-zinc-400">
                      {mod.description}
                    </p>
                    <div className="mt-1 flex flex-wrap items-center gap-2 text-[11px] text-zinc-500">
                      <span>{formatDownloads(mod.downloads)} downloads</span>
                      {mod.categories.slice(0, 3).map((c) => (
                        <span
                          key={c}
                          className="rounded-md bg-zinc-500/10 px-1.5 py-0.5"
                        >
                          {c}
                        </span>
                      ))}
                    </div>
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => handleInspectVersions(mod)}
                  className="inline-flex shrink-0 items-center gap-1.5 rounded-xl border border-zinc-200/80 px-3 py-2 text-xs font-medium hover:border-accent/50 dark:border-white/[0.08]"
                >
                  <Layers className="h-3.5 w-3.5" />
                  Versions
                </button>
              </div>
            ))
          )}
        </div>

        {/* Detail / versions panel */}
        <div className="space-y-4">
          <div className="rounded-2xl border border-zinc-200/80 bg-surface-1 p-4 dark:border-white/[0.06]">
            <h2 className="flex items-center gap-1.5 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
              <Puzzle className="h-4 w-4 shrink-0 text-accent" />
              {selectedMod ? selectedMod.title : "Select a mod"}
            </h2>
            {selectedMod && (
              <>
                <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
                  {selectedMod.description}
                </p>
                <button
                  type="button"
                  onClick={() => {
                    void openUrl(selectedMod.webUrl).catch(() =>
                      onError("Unable to open browser")
                    );
                  }}
                  className="mt-2 inline-flex items-center gap-1 text-[11px] font-medium text-accent hover:underline"
                >
                  <ExternalLink className="h-3 w-3" />
                  Open project page
                </button>
                {selectedMod.galleryUrls.length > 0 && (
                  <div className="mt-3 flex gap-2 overflow-x-auto pb-1">
                    {selectedMod.galleryUrls.slice(0, 5).map((url) => (
                      <img
                        key={url}
                        src={url}
                        alt={`${selectedMod.title} screenshot`}
                        className="h-20 w-32 shrink-0 rounded-lg object-cover"
                      />
                    ))}
                  </div>
                )}
              </>
            )}
            <div className="mt-3 max-h-[360px] space-y-2 overflow-y-auto">
              {selectedMod && versions.length === 0 && (
                <div className="text-xs text-zinc-500">
                  No compatible versions found for {mcVersion} · {loader}.
                </div>
              )}
              {versions.map((ver) => (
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
                        {ver.loaders.join(", ")} ·{" "}
                        {ver.gameVersions.slice(0, 3).join(", ")}
                      </div>
                    </div>
                    <button
                      type="button"
                      disabled={busy || !targetInstance}
                      onClick={() => handleInstall(ver)}
                      className="inline-flex shrink-0 items-center gap-1 rounded-lg bg-accent px-2.5 py-1.5 text-[11px] font-semibold text-white disabled:opacity-50"
                    >
                      <Download className="h-3 w-3" />
                      Install
                    </button>
                  </div>
                  {ver.dependencies.filter((d) => d.dependencyType === "required")
                    .length > 0 && (
                    <div className="mt-1.5 text-[11px] text-zinc-500">
                      Required dependencies are resolved automatically on install.
                    </div>
                  )}
                  {ver.externalDownloadRequired && (
                    <div className="mt-1.5 text-[11px] text-amber-600 dark:text-amber-400">
                      Third-party downloads restricted — use the project page.
                    </div>
                  )}
                </div>
              ))}
            </div>
          </div>
        </div>
      </div>

      {/* Installed mods for target instance */}
      <section className="rounded-2xl border border-zinc-200/80 bg-surface-1 p-4 text-xs dark:border-white/[0.06]">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="font-semibold text-zinc-900 dark:text-zinc-100">
            Installed in {targetInstance ? targetInstance.name : "—"}{" "}
            <span className="font-normal text-zinc-500">
              ({installedMods.length} JARs · drop .jar files anywhere to import)
            </span>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              disabled={!targetInstance}
              onClick={() => {
                if (!targetInstance) return;
                onNavigate("instances", {
                  instanceId: targetInstance.id,
                  tab: "mods",
                });
              }}
              className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200/80 px-2.5 py-1 dark:border-white/[0.08]"
            >
              <FolderOpen className="h-3 w-3" />
              Open in Instances
            </button>
            <button
              type="button"
              disabled={!targetInstance}
              onClick={() => {
                if (!targetInstance) return;
                void launcherApi
                  .openInstanceDirectory(targetInstance.id, "mods")
                  .catch((err: { message?: string }) =>
                    onError(err.message ?? "Failed to open mods folder")
                  );
              }}
              className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200/80 px-2.5 py-1 dark:border-white/[0.08]"
            >
              <FolderOpen className="h-3 w-3" />
              Open mods/
            </button>
          </div>
        </div>

        {installedMods.length === 0 ? (
          <div className="mt-3 rounded-xl border border-dashed border-zinc-300/70 p-4 text-center text-zinc-500 dark:border-white/[0.08]">
            No mods installed yet. Install a compatible version above or import a local JAR.
          </div>
        ) : (
          <div className="mt-3 grid grid-cols-1 gap-2 md:grid-cols-2">
            {installedMods.map((m) => (
              <div
                key={m.fileName}
                className={`flex items-center justify-between gap-2 rounded-xl border border-zinc-200/70 bg-surface-0/50 px-3 py-2 dark:border-white/[0.06] ${
                  m.enabled ? "" : "opacity-60"
                }`}
              >
                <div className="flex min-w-0 items-center gap-2.5">
                  <ModIcon src={installedIcons[m.fileName]} name={m.name} size="md" />
                  <div className="min-w-0">
                    <div className="truncate font-semibold text-zinc-900 dark:text-zinc-100">
                      {m.name}
                    </div>
                    <div className="truncate font-mono text-[11px] text-zinc-500">
                      {m.fileName}
                    </div>
                  </div>
                </div>
                <div className="flex shrink-0 items-center gap-2">
                  <input
                    type="checkbox"
                    title={m.enabled ? "Disable mod" : "Enable mod"}
                    checked={m.enabled}
                    onChange={async (e) => {
                      if (!targetInstance) return;
                      const nextEnabled = e.target.checked;
                      const instanceId = targetInstance.id;
                      // Flip immediately; refetch silently afterwards.
                      setInstalledMods((prev) =>
                        prev.map((x) =>
                          x.fileName === m.fileName
                            ? { ...x, enabled: nextEnabled }
                            : x
                        )
                      );
                      try {
                        await launcherApi.toggleMod(
                          instanceId,
                          m.fileName,
                          nextEnabled
                        );
                        await loadInstalled();
                      } catch (err) {
                        onError((err as { message: string }).message);
                        await loadInstalled();
                      }
                    }}
                    className="h-4 w-4 accent-accent"
                  />
                  {confirmRemove === m.fileName ? (
                    <button
                      type="button"
                      onClick={async () => {
                        if (!targetInstance) return;
                        try {
                          const instanceId = targetInstance.id;
                          await launcherApi.removeMod(
                            instanceId,
                            m.fileName
                          );
                          setInstalledMods((prev) =>
                            prev.filter((x) => x.fileName !== m.fileName)
                          );
                          setConfirmRemove(null);
                          await loadInstalled();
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
                      onClick={() => setConfirmRemove(m.fileName)}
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

        <div className="mt-3 flex flex-wrap gap-2">
          <input
            type="text"
            value={localJarPath}
            onChange={(e) => setLocalJarPath(e.target.value)}
            placeholder="Local .jar path to import..."
            className="min-w-[200px] flex-1 rounded-xl border border-zinc-200/80 bg-surface-0 px-3 py-2 font-mono outline-none focus:border-accent dark:border-white/[0.08]"
          />
          <button
            type="button"
            disabled={busy || !targetInstance || !localJarPath.trim()}
            onClick={handleImportLocal}
            className="inline-flex items-center gap-1.5 rounded-xl bg-accent px-3 py-2 font-semibold text-white disabled:opacity-50"
          >
            <Upload className="h-3.5 w-3.5" />
            Import JAR
          </button>
        </div>
      </section>
    </div>
  );
}
