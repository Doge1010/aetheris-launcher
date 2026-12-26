import { useCallback, useEffect, useRef, useState } from "react";
import {
  CheckCircle2,
  ChevronDown,
  Database,
  Download,
  Loader2,
  Palette,
  Puzzle,
  Search,
  Sparkles,
  Trash2,
} from "lucide-react";
import { launcherApi } from "../services/launcherApi";
import type {
  ContentType,
  InstalledContentEntry,
  InstalledModInfo,
  InstanceSummary,
  ModInstallOutcome,
  ModSearchFilterSource,
  ModSearchResult,
  ModSortBy,
  ModVersionInfo,
} from "../types/launcher";

interface InstanceContentBrowserProps {
  instance: InstanceSummary;
  /** Mods currently present in this instance's mods folder (from the Mods tab). */
  installedMods: InstalledModInfo[];
  /** Called after content was installed successfully. */
  onInstalled: () => Promise<void> | void;
  onError: (msg: string) => void;
}

const INPUT =
  "rounded-lg border border-zinc-200/80 bg-surface-0 px-2.5 py-1.5 text-[11px] outline-none focus:border-accent dark:border-white/[0.08]";

const CONTENT_TYPES: Array<{
  id: ContentType;
  label: string;
  noun: string;
  placeholder: string;
  icon: typeof Puzzle;
}> = [
  {
    id: "mod",
    label: "Mods",
    noun: "mods",
    placeholder: "Search mods (Sodium, Iris, JEI, Create...)",
    icon: Puzzle,
  },
  {
    id: "resourcepack",
    label: "Resource Packs",
    noun: "resource packs",
    placeholder: "Search resource packs (Fresh Animations, Faithful...)",
    icon: Palette,
  },
  {
    id: "shader",
    label: "Shaders",
    noun: "shaders",
    placeholder: "Search shaders (Complementary, BSL, MakeUp...)",
    icon: Sparkles,
  },
  {
    id: "datapack",
    label: "Data Packs",
    noun: "data packs",
    placeholder: "Search data packs (Terralith, Incendium...)",
    icon: Database,
  },
];

function formatDownloads(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return `${n}`;
}

/** Lowercase letters and digits only, for loose title/slug/id comparisons. */
function normalizeKey(value: string): string {
  return value.toLowerCase().replace(/[^a-z0-9]/g, "");
}

/**
 * Best-effort match of a search result against mods already present in the
 * instance's mods folder (for example the mods shipped by a modpack, which the
 * launcher never installed itself and therefore has no install record for).
 */
function findInstalledModMatch(
  project: ModSearchResult,
  installedMods: InstalledModInfo[]
): InstalledModInfo | null {
  const slug = normalizeKey(project.slug);
  const id = normalizeKey(project.id);
  const title = normalizeKey(project.title);
  return (
    installedMods.find((mod) => {
      const modId = mod.modId ? normalizeKey(mod.modId) : "";
      if (modId && (modId === slug || modId === id)) return true;
      const name = normalizeKey(mod.name);
      if (name.length < 6) return false;
      return (
        name === slug || name === id || (title.length >= 6 && name === title)
      );
    }) ?? null
  );
}

const INSTALLED_BADGE =
  "inline-flex shrink-0 items-center gap-1 rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-2 py-1.5 text-[11px] font-semibold text-emerald-700 dark:text-emerald-300";
const UNINSTALL_BTN =
  "inline-flex shrink-0 items-center gap-1 rounded-lg border border-zinc-200/80 px-2 py-1.5 text-[10px] font-medium text-zinc-500 transition hover:border-rose-400/60 hover:text-rose-500 disabled:opacity-50 dark:border-white/[0.08] dark:text-zinc-400";
const CONFIRM_BTN =
  "rounded-lg bg-rose-600 px-2.5 py-1.5 text-[10px] font-semibold text-white transition hover:brightness-110 disabled:opacity-50";
const CANCEL_BTN =
  "rounded-lg border border-zinc-200/80 px-2 py-1.5 text-[10px] font-medium text-zinc-500 transition hover:text-zinc-900 disabled:opacity-50 dark:border-white/[0.08] dark:text-zinc-400 dark:hover:text-zinc-100";

/**
 * In-instance content browser: searches Modrinth/CurseForge for mods,
 * resource packs, shaders and data packs compatible with the instance's
 * Minecraft version (and mod loader for mods). One click installs the newest
 * compatible version straight into this instance's folders; content already
 * present in the instance is marked "Installed" and can't be added twice.
 */
export function InstanceContentBrowser({
  instance,
  installedMods,
  onInstalled,
  onError,
}: InstanceContentBrowserProps) {
  const [contentType, setContentType] = useState<ContentType>("mod");
  const [query, setQuery] = useState("");
  const [source, setSource] = useState<ModSearchFilterSource>("all");
  const [sort, setSort] = useState<ModSortBy>("downloads");
  const [results, setResults] = useState<ModSearchResult[]>([]);
  const [searching, setSearching] = useState(false);
  const [expandedKey, setExpandedKey] = useState<string | null>(null);
  const [versions, setVersions] = useState<ModVersionInfo[]>([]);
  const [loadingVersions, setLoadingVersions] = useState(false);
  const [installingKey, setInstallingKey] = useState<string | null>(null);
  const [uninstallingKey, setUninstallingKey] = useState<string | null>(null);
  /** Project whose Uninstall button is waiting for an inline confirm. */
  const [confirmUninstallKey, setConfirmUninstallKey] = useState<string | null>(
    null
  );
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [outcome, setOutcome] = useState<ModInstallOutcome | null>(null);
  /** Content installed through the launcher for this instance/type(/world). */
  const [installedRecords, setInstalledRecords] = useState<
    InstalledContentEntry[]
  >([]);
  /**
   * Projects just uninstalled here, mapped to the file name that was removed.
   * Keeps the row showing "Install" immediately even while the parent's
   * `installedMods` prop still holds the pre-uninstall folder listing; the
   * entry is dropped again as soon as the refreshed prop no longer lists it.
   */
  const [recentlyRemoved, setRecentlyRemoved] = useState<
    Record<string, string>
  >({});
  /** World folder names in the instance's saves/ folder; null while loading. */
  const [worlds, setWorlds] = useState<string[] | null>(null);
  const [world, setWorld] = useState("");
  const searchToken = useRef(0);
  const versionsToken = useRef(0);
  const worldsToken = useRef(0);
  const installedToken = useRef(0);
  const debounceRef = useRef<number | null>(null);

  const isMod = contentType === "mod";
  const isVanilla = instance.modLoader === "vanilla";
  const typeConfig = CONTENT_TYPES.find((t) => t.id === contentType)!;
  const modsBlocked = isMod && isVanilla;
  const datapacksBlocked =
    contentType === "datapack" && (worlds === null || worlds.length === 0);
  const blocked = modsBlocked || datapacksBlocked;
  const versionLabel = isMod
    ? `${instance.mcVersion} · ${instance.modLoader}`
    : instance.mcVersion;

  // Load available world saves so data packs can be installed into one of them.
  useEffect(() => {
    const token = ++worldsToken.current;
    setWorlds(null);
    setWorld("");
    launcherApi
      .listInstanceFiles(instance.id, "saves")
      .then((entries) => {
        if (worldsToken.current !== token) return;
        const dirs = entries.filter((e) => e.isDir).map((e) => e.name);
        setWorlds(dirs);
        setWorld(dirs[0] ?? "");
      })
      .catch((err: { message?: string }) => {
        if (worldsToken.current !== token) return;
        setWorlds([]);
        onError(err.message ?? "Failed to list worlds");
      });
    return () => {
      worldsToken.current += 1;
    };
  }, [instance.id, onError]);

  // Load what the launcher already installed here, so search results can show
  // "Installed" instead of an install button.
  const loadInstalledRecords = useCallback(async () => {
    if (contentType === "datapack" && !world) {
      setInstalledRecords([]);
      return;
    }
    const token = ++installedToken.current;
    try {
      const records = await launcherApi.listInstalledContent(
        instance.id,
        contentType,
        contentType === "datapack" ? world : undefined
      );
      if (installedToken.current === token) setInstalledRecords(records);
    } catch (err) {
      if (installedToken.current === token) {
        onError(
          (err as { message?: string }).message ??
            "Failed to list installed content"
        );
      }
    }
  }, [instance.id, contentType, world, onError]);

  useEffect(() => {
    setInstalledRecords([]);
    setRecentlyRemoved({});
    void loadInstalledRecords();
    return () => {
      installedToken.current += 1;
    };
  }, [loadInstalledRecords]);

  // Forget optimistic removals once the parent's mod listing catches up.
  useEffect(() => {
    setRecentlyRemoved((prev) => {
      const keys = Object.keys(prev);
      if (keys.length === 0) return prev;
      const next: Record<string, string> = {};
      let changed = false;
      for (const key of keys) {
        if (installedMods.some((m) => m.fileName === prev[key])) {
          next[key] = prev[key];
        } else {
          changed = true;
        }
      }
      return changed ? next : prev;
    });
  }, [installedMods]);

  const runSearch = useCallback(
    async (
      queryText: string,
      nextSource: ModSearchFilterSource,
      nextSort: ModSortBy
    ) => {
      if (blocked) {
        setResults([]);
        return;
      }
      const token = ++searchToken.current;
      setSearching(true);
      setExpandedKey(null);
      setConfirmUninstallKey(null);
      setVersions([]);
      try {
        const hits = await launcherApi.searchMods({
          query: queryText.trim(),
          mcVersion: instance.mcVersion,
          // Mod loaders only apply to mods; other content types are loader-agnostic.
          loader: isMod ? instance.modLoader : null,
          sort: nextSort,
          source: nextSource,
          projectType: contentType,
          offset: 0,
          limit: 12,
        });
        if (searchToken.current === token) setResults(hits);
      } catch (err) {
        if (searchToken.current === token) {
          onError((err as { message: string }).message);
        }
      } finally {
        if (searchToken.current === token) setSearching(false);
      }
    },
    [instance.mcVersion, instance.modLoader, isMod, contentType, blocked, onError]
  );

  // Reset the view whenever the instance or content type changes.
  useEffect(() => {
    setQuery("");
    setSource("all");
    setSort("downloads");
    setStatusMsg(null);
    setOutcome(null);
    setExpandedKey(null);
    setConfirmUninstallKey(null);
    setVersions([]);
    setResults([]);
    setSearching(false);
    searchToken.current += 1;
    versionsToken.current += 1;
    return () => {
      searchToken.current += 1;
      versionsToken.current += 1;
    };
  }, [instance.id, contentType]);

  // Search automatically while typing (debounced) and when source/sort change;
  // popular compatible content loads on its own when the view opens.
  useEffect(() => {
    if (blocked) {
      searchToken.current += 1;
      setSearching(false);
      setResults([]);
      return;
    }
    const timer = window.setTimeout(() => {
      debounceRef.current = null;
      void runSearch(query, source, sort);
    }, 350);
    debounceRef.current = timer;
    return () => {
      window.clearTimeout(timer);
      if (debounceRef.current === timer) debounceRef.current = null;
    };
  }, [instance.id, contentType, blocked, runSearch, query, source, sort]);

  function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    // Skip the debounce wait when the user presses Enter or clicks Search.
    if (debounceRef.current !== null) {
      window.clearTimeout(debounceRef.current);
      debounceRef.current = null;
    }
    setStatusMsg(null);
    void runSearch(query, source, sort);
  }

  async function handleToggleVersions(project: ModSearchResult) {
    // Mods always install their newest compatible version; only non-mod
    // content offers a version picker.
    if (isMod) return;
    const key = `${project.source}:${project.id}`;
    if (expandedKey === key) {
      setExpandedKey(null);
      setVersions([]);
      return;
    }
    setExpandedKey(key);
    setVersions([]);
    setLoadingVersions(true);
    const token = ++versionsToken.current;
    try {
      const list = await launcherApi.listModVersions(
        project.source,
        project.id,
        instance.mcVersion,
        isMod ? instance.modLoader : undefined,
        contentType
      );
      if (versionsToken.current === token) setVersions(list);
    } catch (err) {
      onError((err as { message: string }).message);
    } finally {
      if (versionsToken.current === token) setLoadingVersions(false);
    }
  }

  async function installVersion(
    project: ModSearchResult,
    ver: ModVersionInfo
  ) {
    setInstallingKey(`${project.source}:${ver.versionId}`);
    setStatusMsg(null);
    setOutcome(null);
    try {
      const res = await launcherApi.installContent(
        instance.id,
        ver,
        contentType,
        contentType === "datapack" ? world : undefined
      );
      setOutcome(res);
      const target =
        contentType === "datapack" && world ? ` into world “${world}”` : "";
      if (
        res.installedFiles.length === 0 &&
        res.alreadyInstalled.includes(ver.filename)
      ) {
        setStatusMsg(
          `${ver.filename} is already installed in this instance${target}.`
        );
      } else {
        setStatusMsg(
          `Installed ${res.installedFiles.join(", ") || ver.filename}${target}${
            res.resolvedDependencies.length > 0
              ? ` + dependencies: ${res.resolvedDependencies.join(", ")}`
              : ""
          }`
        );
      }
      await Promise.all([loadInstalledRecords(), Promise.resolve(onInstalled())]);
    } catch (err) {
      onError((err as { message: string }).message);
    } finally {
      setInstallingKey(null);
    }
  }

  /**
   * Removes an installed item from the instance. Launcher-installed content is
   * deleted through its tracking record; mods that were already in the mods
   * folder (modpack-managed) are removed by their matched file name.
   */
  async function handleUninstall(
    project: ModSearchResult,
    recorded: InstalledContentEntry | null,
    modMatch: InstalledModInfo | null
  ) {
    const key = `${project.source}:${project.id}`;
    setUninstallingKey(key);
    setStatusMsg(null);
    setOutcome(null);
    try {
      const target =
        contentType === "datapack" && world
          ? ` from world “${world}”`
          : " from this instance";
      let removedName: string | null = null;
      if (recorded) {
        removedName =
          (await launcherApi.uninstallContent(
            instance.id,
            contentType,
            contentType === "datapack" ? world : undefined,
            project.source,
            project.id
          )) ?? recorded.fileName;
      } else if (modMatch) {
        await launcherApi.removeMod(instance.id, modMatch.fileName);
        removedName = modMatch.fileName;
      } else {
        return;
      }
      // Reflect the removal right away: drop the tracking record and hide any
      // stale folder match until the parent's refreshed listing arrives.
      setInstalledRecords((prev) =>
        prev.filter(
          (r) => !(r.source === project.source && r.projectId === project.id)
        )
      );
      setRecentlyRemoved((prev) => ({ ...prev, [key]: removedName }));
      setConfirmUninstallKey(null);
      setUninstallingKey(null);
      setStatusMsg(`Removed ${removedName}${target}.`);
      void Promise.all([
        loadInstalledRecords(),
        Promise.resolve(onInstalled()),
      ]).catch(() => undefined);
    } catch (err) {
      onError((err as { message: string }).message);
    } finally {
      setUninstallingKey(null);
    }
  }

  /** One-click install: picks the newest compatible version and installs it. */
  async function handleQuickInstall(project: ModSearchResult) {
    const key = `${project.source}:${project.id}`;
    setInstallingKey(key);
    setStatusMsg(null);
    setOutcome(null);
    try {
      const list = await launcherApi.listModVersions(
        project.source,
        project.id,
        instance.mcVersion,
        isMod ? instance.modLoader : undefined,
        contentType
      );
      const latest = list[0];
      if (!latest) {
        onError(
          `No compatible versions of ${project.title} found for ${versionLabel}.`
        );
        return;
      }
      await installVersion(project, latest);
    } catch (err) {
      onError((err as { message: string }).message);
    } finally {
      setInstallingKey((current) => (current === key ? null : current));
    }
  }

  return (
    <div className="space-y-3 text-xs">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h3 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
            Add Content
          </h3>
          <p className="mt-0.5 max-w-2xl text-[11px] leading-relaxed text-zinc-500 dark:text-zinc-400">
            Search Modrinth &amp; CurseForge and install mods, resource packs,
            shaders and data packs straight into this instance (
            {instance.mcVersion}
            {isMod ? (
              <>
                {" · "}
                <span className="capitalize">{instance.modLoader}</span>
              </>
            ) : null}
            ). One click installs the newest compatible version; anything
            already in this instance is marked{" "}
            <span className="font-medium text-emerald-600 dark:text-emerald-400">
              Installed
            </span>{" "}
            and can be uninstalled from here.
          </p>
        </div>
      </div>

      {/* Content type selector */}
      <div
        role="tablist"
        aria-label="Content type"
        className="flex w-fit max-w-full flex-wrap items-center gap-1 rounded-xl bg-zinc-100/80 p-1 dark:bg-white/[0.03]"
      >
        {CONTENT_TYPES.map((t) => {
          const active = contentType === t.id;
          return (
            <button
              key={t.id}
              type="button"
              role="tab"
              aria-selected={active}
              onClick={() => setContentType(t.id)}
              className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-[11px] font-medium transition ${
                active
                  ? "bg-surface-1 text-accent shadow-sm ring-1 ring-accent/20"
                  : "text-zinc-500 hover:text-zinc-900 dark:text-zinc-400 dark:hover:text-zinc-100"
              }`}
            >
              <t.icon className="h-3.5 w-3.5" />
              {t.label}
            </button>
          );
        })}
      </div>

      {modsBlocked ? (
        <div className="rounded-lg border border-dashed border-amber-400/40 bg-amber-400/5 px-3 py-2.5 text-[11px] leading-relaxed text-zinc-600 dark:text-zinc-300">
          This instance is vanilla, so it can&apos;t load mods yet. Change its
          mod loader in the <span className="font-medium">Settings</span> tab
          (Fabric, Forge, NeoForge or Quilt) to add mods here. Resource packs,
          shaders and data packs can still be added from the tabs above.
        </div>
      ) : datapacksBlocked ? (
        <div className="rounded-lg border border-dashed border-zinc-300/70 px-3 py-2.5 text-[11px] leading-relaxed text-zinc-600 dark:border-white/[0.08] dark:text-zinc-300">
          {worlds === null ? (
            <span className="inline-flex items-center gap-2">
              <Loader2 className="h-3.5 w-3.5 animate-spin" /> Looking for world
              saves in this instance…
            </span>
          ) : (
            <>
              Data packs are installed into a world&apos;s{" "}
              <code className="font-mono">datapacks/</code> folder, and this
              instance has no saved worlds yet. Launch it once and create a
              world, then come back here to add data packs.
            </>
          )}
        </div>
      ) : (
        <>
          <form onSubmit={handleSubmit} className="flex flex-wrap gap-2">
            <div className="relative min-w-[180px] flex-1">
              <Search className="absolute left-2.5 top-2 h-3.5 w-3.5 text-zinc-400" />
              <input
                type="text"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder={typeConfig.placeholder}
                className="w-full rounded-lg border border-zinc-200/80 bg-surface-0 py-1.5 pl-8 pr-2.5 text-[11px] outline-none focus:border-accent dark:border-white/[0.08]"
              />
            </div>
            <select
              value={source}
              onChange={(e) => setSource(e.target.value as ModSearchFilterSource)}
              title="Content source"
              className={INPUT}
            >
              <option value="all">All sources</option>
              <option value="modrinth">Modrinth</option>
              <option value="curseforge">CurseForge</option>
            </select>
            <select
              value={sort}
              onChange={(e) => setSort(e.target.value as ModSortBy)}
              title="Sort results"
              className={INPUT}
            >
              <option value="downloads">Most downloaded</option>
              <option value="relevance">Relevance</option>
              <option value="updated">Recently updated</option>
            </select>
            <button
              type="submit"
              disabled={searching}
              className="rounded-lg bg-accent px-3.5 py-1.5 text-[11px] font-semibold text-white transition hover:brightness-110 disabled:opacity-50"
            >
              {searching ? "Searching..." : "Search"}
            </button>
          </form>

          {contentType === "shader" && (
            <div className="rounded-lg border border-zinc-200/70 bg-surface-0/50 px-3 py-2 text-[11px] leading-relaxed text-zinc-500 dark:border-white/[0.06] dark:text-zinc-400">
              {isVanilla
                ? "Shader packs are installed to shaderpacks/, but vanilla Minecraft can't load them. Switch this instance to Fabric/NeoForge and add Iris from Mods (or use OptiFine) to see them in-game."
                : "Shader packs are loaded in-game by Iris (Fabric, Quilt, NeoForge) or OptiFine. Install Iris from the Mods tab to use them."}
            </div>
          )}

          {contentType === "datapack" && worlds && worlds.length > 0 && (
            <div className="flex flex-wrap items-center gap-2 rounded-lg border border-zinc-200/70 bg-surface-0/50 px-3 py-2 text-[11px] dark:border-white/[0.06]">
              <label
                htmlFor="datapack-world"
                className="font-medium text-zinc-700 dark:text-zinc-200"
              >
                Install into world
              </label>
              <select
                id="datapack-world"
                value={world}
                onChange={(e) => setWorld(e.target.value)}
                className={INPUT}
              >
                {worlds.map((w) => (
                  <option key={w} value={w}>
                    {w}
                  </option>
                ))}
              </select>
              <span className="font-mono text-[10px] text-zinc-500 dark:text-zinc-400">
                saves/{world}/datapacks
              </span>
            </div>
          )}

          {statusMsg && (
            <div className="flex items-start gap-2 rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-[11px] text-emerald-700 dark:text-emerald-300">
              <Sparkles className="mt-0.5 h-3.5 w-3.5 shrink-0" />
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
                    {outcome.externalLinks.join(", ")}.
                  </div>
                )}
              </div>
            </div>
          )}

          <div className="max-h-[26rem] space-y-2 overflow-y-auto pr-0.5">
            {searching && results.length === 0 ? (
              <div className="flex items-center justify-center gap-2 rounded-lg border border-dashed border-zinc-300/70 p-4 text-[11px] text-zinc-500 dark:border-white/[0.08]">
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
                Searching compatible {typeConfig.noun}…
              </div>
            ) : results.length === 0 ? (
              <div className="rounded-lg border border-dashed border-zinc-300/70 p-4 text-center text-[11px] text-zinc-500 dark:border-white/[0.08]">
                {query.trim()
                  ? `No ${typeConfig.noun} found for “${query.trim()}” on ${versionLabel}.`
                  : `No compatible ${typeConfig.noun} found for ${versionLabel}.`}
              </div>
            ) : (
              results.map((project) => {
                const key = `${project.source}:${project.id}`;
                const expanded = expandedKey === key;
                const recorded = installedRecords.find(
                  (r) => r.source === project.source && r.projectId === project.id
                );
                // Modpack mods (and anything added outside the launcher) have
                // no install record; fall back to matching the mods folder.
                // A file that was just uninstalled is ignored until the
                // parent's refreshed mod listing drops it.
                const folderMatch =
                  !recorded && isMod
                    ? findInstalledModMatch(project, installedMods)
                    : null;
                const modMatch =
                  folderMatch && recentlyRemoved[key] === folderMatch.fileName
                    ? null
                    : folderMatch;
                const quickInstalling = installingKey === key;
                const uninstalling = uninstallingKey === key;
                const confirmingUninstall = confirmUninstallKey === key;
                return (
                  <div
                    key={key}
                    className={`rounded-lg border bg-surface-1 ${
                      expanded
                        ? "border-accent/50"
                        : "border-zinc-200/70 dark:border-white/[0.06]"
                    }`}
                  >
                    <div className="flex items-center justify-between gap-3 p-2.5">
                      <div className="flex min-w-0 items-center gap-2.5">
                        {project.iconUrl ? (
                          <img
                            src={project.iconUrl}
                            alt=""
                            className="h-8 w-8 shrink-0 rounded-lg object-cover"
                          />
                        ) : (
                          <span className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-accent/15 text-[11px] font-bold text-accent">
                            {project.title.slice(0, 1).toUpperCase()}
                          </span>
                        )}
                        <div className="min-w-0">
                          <div className="flex flex-wrap items-center gap-1.5">
                            <span className="truncate font-semibold text-zinc-900 dark:text-zinc-100">
                              {project.title}
                            </span>
                            <span className="rounded bg-accent/15 px-1 py-0.5 text-[9px] font-semibold uppercase text-accent">
                              {project.source}
                            </span>
                            {project.author && (
                              <span className="text-[10px] text-zinc-500">
                                by {project.author}
                              </span>
                            )}
                          </div>
                          <p className="mt-0.5 line-clamp-2 text-[11px] text-zinc-500 dark:text-zinc-400">
                            {project.description}
                          </p>
                          <div className="mt-0.5 text-[10px] text-zinc-500">
                            {formatDownloads(project.downloads)} downloads
                            {project.categories.length > 0
                              ? ` · ${project.categories.slice(0, 3).join(", ")}`
                              : ""}
                          </div>
                        </div>
                      </div>

                      {recorded ? (
                        <div className="flex shrink-0 flex-wrap items-center justify-end gap-1.5">
                          <span
                            className={INSTALLED_BADGE}
                            title={`Installed as ${recorded.fileName}`}
                          >
                            <CheckCircle2 className="h-3.5 w-3.5" />
                            Installed
                          </span>
                          {confirmingUninstall ? (
                            <>
                              <button
                                type="button"
                                disabled={uninstallingKey !== null}
                                onClick={() =>
                                  void handleUninstall(project, recorded, null)
                                }
                                className={CONFIRM_BTN}
                              >
                                {uninstalling ? "Removing…" : "Confirm"}
                              </button>
                              <button
                                type="button"
                                disabled={uninstallingKey !== null}
                                onClick={() => setConfirmUninstallKey(null)}
                                className={CANCEL_BTN}
                              >
                                Cancel
                              </button>
                            </>
                          ) : (
                            <>
                              {!isMod && (
                                <button
                                  type="button"
                                  onClick={() =>
                                    void handleToggleVersions(project)
                                  }
                                  aria-expanded={expanded}
                                  title="Choose a different version"
                                  className={`inline-flex items-center gap-0.5 rounded-lg border px-2 py-1.5 text-[10px] font-medium transition ${
                                    expanded
                                      ? "border-accent/50 bg-accent/10 text-accent"
                                      : "border-zinc-200/80 text-zinc-600 hover:border-accent/50 dark:border-white/[0.08] dark:text-zinc-300"
                                  }`}
                                >
                                  <ChevronDown
                                    className={`h-3 w-3 transition ${
                                      expanded ? "rotate-180" : ""
                                    }`}
                                  />
                                  Versions
                                </button>
                              )}
                              <button
                                type="button"
                                disabled={
                                  uninstallingKey !== null ||
                                  installingKey !== null
                                }
                                onClick={() => setConfirmUninstallKey(key)}
                                title={`Uninstall ${recorded.fileName}`}
                                className={UNINSTALL_BTN}
                              >
                                <Trash2 className="h-3 w-3" />
                                Uninstall
                              </button>
                            </>
                          )}
                        </div>
                      ) : modMatch ? (
                        <div className="flex shrink-0 flex-wrap items-center justify-end gap-1.5">
                          <span
                            className={INSTALLED_BADGE}
                            title={`Already present in this instance's mods folder (${modMatch.fileName})`}
                          >
                            <CheckCircle2 className="h-3.5 w-3.5" />
                            Installed
                          </span>
                          {confirmingUninstall ? (
                            <>
                              <button
                                type="button"
                                disabled={uninstallingKey !== null}
                                onClick={() =>
                                  void handleUninstall(project, null, modMatch)
                                }
                                className={CONFIRM_BTN}
                              >
                                {uninstalling ? "Removing…" : "Confirm"}
                              </button>
                              <button
                                type="button"
                                disabled={uninstallingKey !== null}
                                onClick={() => setConfirmUninstallKey(null)}
                                className={CANCEL_BTN}
                              >
                                Cancel
                              </button>
                            </>
                          ) : (
                            <button
                              type="button"
                              disabled={
                                uninstallingKey !== null ||
                                installingKey !== null
                              }
                              onClick={() => setConfirmUninstallKey(key)}
                              title={`Uninstall ${modMatch.fileName} from the mods folder`}
                              className={UNINSTALL_BTN}
                            >
                              <Trash2 className="h-3 w-3" />
                              Uninstall
                            </button>
                          )}
                        </div>
                      ) : (
                        <div className="flex shrink-0 items-center gap-1.5">
                          <button
                            type="button"
                            disabled={installingKey !== null}
                            onClick={() => void handleQuickInstall(project)}
                            title={`Install the newest compatible version for ${versionLabel}`}
                            className="inline-flex items-center gap-1 rounded-lg bg-accent px-2.5 py-1.5 text-[11px] font-semibold text-white transition hover:brightness-110 disabled:opacity-50"
                          >
                            {quickInstalling ? (
                              <Loader2 className="h-3 w-3 animate-spin" />
                            ) : (
                              <Download className="h-3 w-3" />
                            )}
                            {quickInstalling ? "Installing…" : "Install"}
                          </button>
                          {!isMod && (
                            <button
                              type="button"
                              onClick={() => void handleToggleVersions(project)}
                              aria-expanded={expanded}
                              title="Pick a specific version"
                              className={`inline-flex items-center gap-0.5 rounded-lg border px-2 py-1.5 text-[10px] font-medium transition ${
                                expanded
                                  ? "border-accent/50 bg-accent/10 text-accent"
                                  : "border-zinc-200/80 text-zinc-600 hover:border-accent/50 dark:border-white/[0.08] dark:text-zinc-300"
                              }`}
                            >
                              <ChevronDown
                                className={`h-3 w-3 transition ${
                                  expanded ? "rotate-180" : ""
                                }`}
                              />
                              Versions
                            </button>
                          )}
                        </div>
                      )}
                    </div>

                    {expanded && !modMatch && !isMod && (
                      <div className="space-y-1.5 border-t border-zinc-200/70 p-2.5 dark:border-white/[0.06]">
                        {loadingVersions ? (
                          <div className="flex items-center gap-2 text-[11px] text-zinc-500">
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                            Loading compatible versions…
                          </div>
                        ) : versions.length === 0 ? (
                          <div className="text-[11px] text-zinc-500">
                            No compatible versions found for {versionLabel}.
                          </div>
                        ) : (
                          versions.map((ver) => {
                            const busy =
                              installingKey ===
                              `${project.source}:${ver.versionId}`;
                            const isCurrent =
                              recorded?.versionId === ver.versionId;
                            return (
                              <div
                                key={ver.versionId}
                                className="flex items-center justify-between gap-3 rounded-lg border border-zinc-200/60 bg-surface-0/60 px-2.5 py-2 dark:border-white/[0.06]"
                              >
                                <div className="min-w-0">
                                  <div className="truncate text-[11px] font-medium">
                                    {ver.versionNumber}
                                    {ver.name &&
                                      ver.name !== ver.versionNumber && (
                                        <span className="font-normal text-zinc-500">
                                          {" "}
                                          · {ver.name}
                                        </span>
                                      )}
                                  </div>
                                  <div className="truncate text-[10px] text-zinc-500">
                                    {ver.loaders.length > 0
                                      ? `${ver.loaders.join(", ")} · `
                                      : ""}
                                    {ver.gameVersions.slice(0, 4).join(", ")}
                                    {ver.size > 0
                                      ? ` · ${(ver.size / (1024 * 1024)).toFixed(1)} MB`
                                      : ""}
                                  </div>
                                  {ver.externalDownloadRequired && (
                                    <div className="mt-0.5 text-[10px] text-amber-600 dark:text-amber-400">
                                      Third-party downloads restricted — use the
                                      project page.
                                    </div>
                                  )}
                                </div>
                                {isCurrent ? (
                                  <span
                                    className={`${INSTALLED_BADGE} !py-1`}
                                    title={`Installed as ${recorded.fileName}`}
                                  >
                                    <CheckCircle2 className="h-3 w-3" />
                                    Installed
                                  </span>
                                ) : (
                                  <button
                                    type="button"
                                    disabled={installingKey !== null}
                                    onClick={() =>
                                      void installVersion(project, ver)
                                    }
                                    className="inline-flex shrink-0 items-center gap-1 rounded-lg bg-accent px-2.5 py-1.5 text-[11px] font-semibold text-white transition hover:brightness-110 disabled:opacity-50"
                                  >
                                    {busy ? (
                                      <Loader2 className="h-3 w-3 animate-spin" />
                                    ) : (
                                      <Download className="h-3 w-3" />
                                    )}
                                    {busy ? "Installing…" : "Install"}
                                  </button>
                                )}
                              </div>
                            );
                          })
                        )}
                      </div>
                    )}
                  </div>
                );
              })
            )}
          </div>
        </>
      )}
    </div>
  );
}
