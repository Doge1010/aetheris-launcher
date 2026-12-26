import { useEffect, useState } from "react";
import {
  Check,
  Download,
  FolderOpen,
  Info,
  KeyRound,
  Monitor,
  Package,
  Palette,
  RefreshCw,
  RotateCcw,
  Save,
} from "lucide-react";
import { launcherApi } from "../services/launcherApi";
import type {
  AppSettings,
  DirectoryTarget,
  InstanceSummary,
  JavaInstallation,
  ModLoader,
  StorageStats,
  SystemOverview,
  ThemeMode,
  UpdateCheckResult,
} from "../types/launcher";

interface SettingsPageProps {
  appVersion: string;
  settings: AppSettings;
  system: SystemOverview;
  storage: StorageStats;
  instances: InstanceSummary[];
  javaInstallations: JavaInstallation[];
  saving: boolean;
  onSave: (next: AppSettings) => Promise<void>;
  onReset: () => Promise<void>;
  onRefreshJava: () => Promise<void>;
  onInstallJava: (major: number) => Promise<void>;
  onOpenDir: (target: DirectoryTarget) => void;
}

const LANGUAGES = [
  { code: "en", label: "English" },
  { code: "de", label: "Deutsch" },
  { code: "es", label: "Español" },
  { code: "fr", label: "Français" },
  { code: "pl", label: "Polski" },
  { code: "uk", label: "Українська" },
];

const INPUT_CLASS =
  "mt-1.5 w-full rounded-xl border border-zinc-200/80 bg-surface-0 px-3 py-2 text-xs text-zinc-900 outline-none focus:border-accent dark:border-white/[0.08] dark:text-zinc-100";

const ACCENT_PRESETS = [
  { name: "Cobalt", hex: "#3b82f6" },
  { name: "Emerald", hex: "#10b981" },
  { name: "Violet", hex: "#8b5cf6" },
  { name: "Rose", hex: "#f43f5e" },
  { name: "Amber", hex: "#f59e0b" },
  { name: "Cyan", hex: "#06b6d4" },
];

const LOADERS: ModLoader[] = ["vanilla", "fabric", "forge", "neoforge", "quilt"];

export function SettingsPage({
  appVersion,
  settings,
  system,
  storage,
  instances,
  javaInstallations,
  saving,
  onSave,
  onReset,
  onRefreshJava,
  onInstallJava,
  onOpenDir,
}: SettingsPageProps) {
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [savedNotice, setSavedNotice] = useState(false);
  const [installingJava, setInstallingJava] = useState<number | null>(null);
  const [updateResult, setUpdateResult] = useState<UpdateCheckResult | null>(null);
  const [checkingUpdates, setCheckingUpdates] = useState(false);
  const [updateError, setUpdateError] = useState<string | null>(null);
  const updateRepo = draft.integrations.updateRepo ?? "";

  useEffect(() => {
    setDraft(settings);
  }, [settings]);

  const maxHostRam = Math.max(2048, Math.min(32768, system.totalMemoryMb));
  const isDirty = JSON.stringify(draft) !== JSON.stringify(settings);

  async function handleSave() {
    await onSave(draft);
    setSavedNotice(true);
    setTimeout(() => setSavedNotice(false), 2000);
  }

  async function handleInstallJava(major: number) {
    setInstallingJava(major);
    try {
      await onInstallJava(major);
    } finally {
      setInstallingJava(null);
    }
  }

  return (
    <div className="mx-auto flex max-w-4xl flex-col gap-6 p-6 md:p-8">
      <header className="flex flex-wrap items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-semibold tracking-tight text-zinc-900 dark:text-white">
            Settings
          </h1>
          <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
            Persisted to local SQLite via Rust backend validation
          </p>
        </div>

        <div className="flex items-center gap-2.5">
          <button
            type="button"
            disabled={saving}
            onClick={onReset}
            className="flex items-center gap-2 rounded-xl border border-zinc-200/80 px-3.5 py-2 text-xs font-medium text-zinc-700 transition hover:bg-zinc-100 dark:border-white/[0.08] dark:text-zinc-300 dark:hover:bg-white/[0.05]"
          >
            <RotateCcw className="h-3.5 w-3.5" />
            Reset Defaults
          </button>

          <button
            type="button"
            disabled={saving || !isDirty}
            onClick={handleSave}
            className="flex items-center gap-2 rounded-xl bg-accent px-4 py-2 text-xs font-semibold text-white transition hover:brightness-110 disabled:cursor-not-allowed disabled:opacity-50"
          >
            {savedNotice ? (
              <>
                <Check className="h-3.5 w-3.5" />
                Saved
              </>
            ) : (
              <>
                <Save className="h-3.5 w-3.5" />
                {saving ? "Saving..." : "Save Changes"}
              </>
            )}
          </button>
        </div>
      </header>

      {/* Appearance & General */}
      <section className="rounded-2xl border border-zinc-200/80 bg-surface-1 p-5 dark:border-white/[0.06]">
        <h2 className="flex items-center gap-2 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
          <Palette className="h-4 w-4 text-accent" />
          General &amp; Appearance
        </h2>
        <div className="mt-4 grid grid-cols-1 gap-5 md:grid-cols-2">
          <div>
            <label className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
              Theme Mode
            </label>
            <div className="mt-2 grid grid-cols-3 gap-2">
              {(["dark", "light", "system"] as ThemeMode[]).map((mode) => (
                <button
                  key={mode}
                  type="button"
                  onClick={() =>
                    setDraft((d) => ({ ...d, theme: { ...d.theme, mode } }))
                  }
                  className={`rounded-xl border px-3 py-2 text-xs font-medium capitalize transition ${
                    draft.theme.mode === mode
                      ? "border-accent bg-accent/15 text-accent"
                      : "border-zinc-200/80 text-zinc-600 hover:border-zinc-300 dark:border-white/[0.08] dark:text-zinc-400"
                  }`}
                >
                  {mode}
                </button>
              ))}
            </div>
          </div>

          <div>
            <label className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
              Accent Color
            </label>
            <div className="mt-2 flex flex-wrap items-center gap-2">
              {ACCENT_PRESETS.map((preset) => (
                <button
                  key={preset.hex}
                  type="button"
                  title={preset.name}
                  onClick={() =>
                    setDraft((d) => ({
                      ...d,
                      theme: { ...d.theme, accentColor: preset.hex },
                    }))
                  }
                  className={`h-7 w-7 rounded-full transition-transform ${
                    draft.theme.accentColor.toLowerCase() === preset.hex
                      ? "scale-110 ring-2 ring-white ring-offset-2 ring-offset-surface-1"
                      : "hover:scale-105"
                  }`}
                  style={{ backgroundColor: preset.hex }}
                />
              ))}
              <input
                type="color"
                value={draft.theme.accentColor}
                onChange={(e) =>
                  setDraft((d) => ({
                    ...d,
                    theme: { ...d.theme, accentColor: e.target.value },
                  }))
                }
                aria-label="Custom accent color"
                className="h-7 w-9 cursor-pointer rounded-lg border border-zinc-200/80 bg-transparent p-0.5 dark:border-white/[0.1]"
              />
            </div>
          </div>

          <label className="flex items-center justify-between rounded-xl border border-zinc-200/70 px-3.5 py-3 text-xs dark:border-white/[0.06]">
            <span className="font-medium text-zinc-700 dark:text-zinc-300">
              Close to System Tray
            </span>
            <input
              type="checkbox"
              checked={draft.general.closeToTray}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  general: { ...d.general, closeToTray: e.target.checked },
                }))
              }
              className="h-4 w-4 accent-accent"
            />
          </label>

          <label className="flex items-center justify-between rounded-xl border border-zinc-200/70 px-3.5 py-3 text-xs dark:border-white/[0.06]">
            <span className="font-medium text-zinc-700 dark:text-zinc-300">
              Reduce Motion &amp; Animations
            </span>
            <input
              type="checkbox"
              checked={draft.theme.reducedMotion}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  theme: { ...d.theme, reducedMotion: e.target.checked },
                }))
              }
              className="h-4 w-4 accent-accent"
            />
          </label>

          <div>
            <label className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
              Language
            </label>
            <select
              value={draft.general.language}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  general: { ...d.general, language: e.target.value },
                }))
              }
              className={INPUT_CLASS}
            >
              {LANGUAGES.map((lang) => (
                <option key={lang.code} value={lang.code}>
                  {lang.label}
                </option>
              ))}
            </select>
            <p className="mt-1 text-[11px] text-zinc-500">
              Stored with your settings; additional UI translations are planned.
            </p>
          </div>

          <label className="flex items-center justify-between rounded-xl border border-zinc-200/70 px-3.5 py-3 text-xs dark:border-white/[0.06]">
            <span className="font-medium text-zinc-700 dark:text-zinc-300">
              Launch Launcher on System Startup
            </span>
            <input
              type="checkbox"
              checked={draft.general.launchOnStartup}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  general: {
                    ...d.general,
                    launchOnStartup: e.target.checked,
                  },
                }))
              }
              className="h-4 w-4 accent-accent"
            />
          </label>

          <div className="md:col-span-2">
            <label className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
              Custom Home Background Artwork Path (PNG / JPG / WebP)
            </label>
            <div className="flex gap-2">
              <input
                type="text"
                value={draft.theme.customBackgroundPath ?? ""}
                onChange={(e) =>
                  setDraft((d) => ({
                    ...d,
                    theme: {
                      ...d.theme,
                      customBackgroundPath: e.target.value || null,
                    },
                  }))
                }
                placeholder="/home/user/Pictures/background.png"
                className={`${INPUT_CLASS} font-mono`}
              />
              {draft.theme.customBackgroundPath && (
                <button
                  type="button"
                  onClick={() =>
                    setDraft((d) => ({
                      ...d,
                      theme: { ...d.theme, customBackgroundPath: null },
                    }))
                  }
                  className="mt-1.5 shrink-0 rounded-xl border border-zinc-200/80 px-3 py-2 text-xs font-medium text-zinc-600 hover:border-rose-400/50 dark:border-white/[0.08] dark:text-zinc-300"
                >
                  Clear
                </button>
              )}
            </div>
            <p className="mt-1 text-[11px] text-zinc-500">
              Rendered on the Home screen after saving. Leave empty for the built-in accent glow.
            </p>
          </div>
        </div>
      </section>

      {/* Minecraft & Java Defaults */}
      <section className="rounded-2xl border border-zinc-200/80 bg-surface-1 p-5 dark:border-white/[0.06]">
        <h2 className="flex items-center gap-2 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
          <Package className="h-4 w-4 text-accent" />
          Minecraft &amp; Java Defaults
        </h2>
        <div className="mt-4 grid grid-cols-1 gap-4 md:grid-cols-2">
          <div>
            <label className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
              Default Minecraft Version
            </label>
            <input
              type="text"
              value={draft.minecraft.defaultVersion}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  minecraft: { ...d.minecraft, defaultVersion: e.target.value },
                }))
              }
              className="mt-1.5 w-full rounded-xl border border-zinc-200/80 bg-surface-0 px-3 py-2 text-xs text-zinc-900 outline-none focus:border-accent dark:border-white/[0.08] dark:text-zinc-100"
            />
          </div>

          <div>
            <label className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
              Default Mod Loader
            </label>
            <select
              value={draft.minecraft.defaultLoader}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  minecraft: {
                    ...d.minecraft,
                    defaultLoader: e.target.value as ModLoader,
                  },
                }))
              }
              className="mt-1.5 w-full rounded-xl border border-zinc-200/80 bg-surface-0 px-3 py-2 text-xs capitalize text-zinc-900 outline-none focus:border-accent dark:border-white/[0.08] dark:text-zinc-100"
            >
              {LOADERS.map((loader) => (
                <option key={loader} value={loader}>
                  {loader}
                </option>
              ))}
            </select>
          </div>

          <div>
            <label className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
              Default Instance (pre-selected on Home)
            </label>
            <select
              value={draft.minecraft.defaultInstanceId ?? ""}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  minecraft: {
                    ...d.minecraft,
                    defaultInstanceId: e.target.value || null,
                  },
                }))
              }
              className={INPUT_CLASS}
            >
              <option value="">Automatic (most recently played)</option>
              {instances.map((inst) => (
                <option key={inst.id} value={inst.id}>
                  {inst.name} ({inst.mcVersion} · {inst.modLoader})
                </option>
              ))}
            </select>
          </div>

          <div>
            <label className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
              Java Executable Override
            </label>
            <input
              type="text"
              value={draft.minecraft.javaExecutable ?? ""}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  minecraft: {
                    ...d.minecraft,
                    javaExecutable: e.target.value || null,
                  },
                }))
              }
              placeholder="Auto-detect (leave empty)"
              className={`${INPUT_CLASS} font-mono`}
            />
          </div>

          <div>
            <div className="flex justify-between text-xs font-medium text-zinc-600 dark:text-zinc-400">
              <span>Max Memory Allocation</span>
              <span className="text-zinc-900 dark:text-zinc-200">
                {draft.minecraft.maxMemoryMb} MB
              </span>
            </div>
            <input
              type="range"
              min={512}
              max={maxHostRam}
              step={256}
              value={draft.minecraft.maxMemoryMb}
              onChange={(e) => {
                const maxMemoryMb = Number(e.target.value);
                setDraft((d) => ({
                  ...d,
                  minecraft: {
                    ...d.minecraft,
                    maxMemoryMb,
                    minMemoryMb: Math.min(d.minecraft.minMemoryMb, maxMemoryMb),
                  },
                }));
              }}
              className="mt-2 w-full accent-accent"
            />
          </div>

          <div>
            <div className="flex justify-between text-xs font-medium text-zinc-600 dark:text-zinc-400">
              <span>Min Memory Allocation</span>
              <span className="text-zinc-900 dark:text-zinc-200">
                {draft.minecraft.minMemoryMb} MB
              </span>
            </div>
            <input
              type="range"
              min={256}
              max={draft.minecraft.maxMemoryMb}
              step={256}
              value={draft.minecraft.minMemoryMb}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  minecraft: {
                    ...d.minecraft,
                    minMemoryMb: Number(e.target.value),
                  },
                }))
              }
              className="mt-2 w-full accent-accent"
            />
          </div>

          <div className="md:col-span-2">
            <label className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
              Default JVM Arguments
            </label>
            <input
              type="text"
              value={draft.minecraft.jvmArgs}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  minecraft: { ...d.minecraft, jvmArgs: e.target.value },
                }))
              }
              className="mt-1.5 w-full rounded-xl border border-zinc-200/80 bg-surface-0 px-3 py-2 font-mono text-xs text-zinc-900 outline-none focus:border-accent dark:border-white/[0.08] dark:text-zinc-100"
            />
          </div>

          <div>
            <label className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
              Game Window Width
            </label>
            <input
              type="number"
              min={640}
              max={7680}
              value={draft.minecraft.gameWidth}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  minecraft: {
                    ...d.minecraft,
                    gameWidth: Number(e.target.value),
                  },
                }))
              }
              className={INPUT_CLASS}
            />
          </div>

          <div>
            <label className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
              Game Window Height
            </label>
            <input
              type="number"
              min={480}
              max={4320}
              value={draft.minecraft.gameHeight}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  minecraft: {
                    ...d.minecraft,
                    gameHeight: Number(e.target.value),
                  },
                }))
              }
              className={INPUT_CLASS}
            />
          </div>

          <label className="flex items-center justify-between rounded-xl border border-zinc-200/70 px-3.5 py-3 text-xs dark:border-white/[0.06] md:col-span-2">
            <span className="font-medium text-zinc-700 dark:text-zinc-300">
              Launch Minecraft in Fullscreen
            </span>
            <input
              type="checkbox"
              checked={draft.minecraft.fullscreen}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  minecraft: {
                    ...d.minecraft,
                    fullscreen: e.target.checked,
                  },
                }))
              }
              className="h-4 w-4 accent-accent"
            />
          </label>
        </div>

        {/* Detected Java Runtimes */}
        <div className="mt-5 rounded-xl border border-zinc-200/70 bg-surface-0/60 p-4 dark:border-white/[0.06] dark:bg-white/[0.02]">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="text-xs font-semibold text-zinc-800 dark:text-zinc-200">
              Detected Java Runtimes ({javaInstallations.length})
            </div>
            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onClick={onRefreshJava}
                className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200/80 px-2.5 py-1 text-[11px] font-medium text-zinc-700 hover:border-accent/40 dark:border-white/[0.08] dark:text-zinc-300"
              >
                <RefreshCw className="h-3 w-3" />
                Scan
              </button>
              {[8, 17, 21].map((major) => (
                <button
                  key={major}
                  type="button"
                  disabled={installingJava !== null}
                  onClick={() => handleInstallJava(major)}
                  className="inline-flex items-center gap-1 rounded-lg bg-accent/15 px-2.5 py-1 text-[11px] font-medium text-accent hover:bg-accent/25 disabled:opacity-50"
                >
                  <Download className="h-3 w-3" />
                  {installingJava === major ? `Installing ${major}...` : `Install JRE ${major}`}
                </button>
              ))}
            </div>
          </div>

          {javaInstallations.length === 0 ? (
            <p className="mt-2.5 text-xs text-zinc-500 dark:text-zinc-400">
              No Java installations found on PATH or standard directories. Install one above or let PLAY download the required Temurin JRE automatically.
            </p>
          ) : (
            <div className="mt-3 space-y-1.5">
              {javaInstallations.map((jvm) => (
                <div
                  key={jvm.path}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-lg bg-surface-1 px-3 py-2 text-xs"
                >
                  <div className="min-w-0">
                    <span className="font-semibold text-zinc-900 dark:text-zinc-100">
                      Java {jvm.majorVersion}
                    </span>{" "}
                    <span className="text-zinc-500 dark:text-zinc-400">
                      ({jvm.versionString} · {jvm.vendor})
                    </span>
                    <div className="truncate font-mono text-[11px] text-zinc-500">
                      {jvm.path}
                    </div>
                  </div>
                  {jvm.isManaged && (
                    <span className="rounded-md bg-accent/15 px-2 py-0.5 text-[10px] font-semibold text-accent">
                      Managed
                    </span>
                  )}
                </div>
              ))}
            </div>
          )}
        </div>
      </section>

      {/* Integrations (API Keys / Client IDs — never hardcoded) */}
      <section className="rounded-2xl border border-zinc-200/80 bg-surface-1 p-5 dark:border-white/[0.06]">
        <h2 className="flex items-center gap-2 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
          <KeyRound className="h-4 w-4 text-accent" />
          API &amp; Authentication Integrations
        </h2>
        <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
          Stored locally in SQLite (or supply via AETHERIS_MS_CLIENT_ID / AETHERIS_CURSEFORGE_API_KEY).
        </p>
        <div className="mt-4 grid grid-cols-1 gap-4 md:grid-cols-2">
          <div>
            <label className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
              Microsoft Azure Client ID
            </label>
            <input
              type="text"
              value={draft.integrations.microsoftClientId ?? ""}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  integrations: {
                    ...d.integrations,
                    microsoftClientId: e.target.value || null,
                  },
                }))
              }
              placeholder="xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx"
              className="mt-1.5 w-full rounded-xl border border-zinc-200/80 bg-surface-0 px-3 py-2 font-mono text-xs outline-none focus:border-accent dark:border-white/[0.08]"
            />
            <p className="mt-1.5 text-[11px] leading-relaxed text-zinc-500 dark:text-zinc-400">
              Application (client) ID from a Microsoft Entra app registration
              that allows personal Microsoft accounts. Add the redirect URI{" "}
              <code className="font-mono">http://localhost</code> under
              &ldquo;Mobile and desktop applications&rdquo;. No client secret
              is needed.
            </p>
          </div>

          <div>
            <label className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
              CurseForge API Key
            </label>
            <input
              type="password"
              value={draft.integrations.curseforgeApiKey ?? ""}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  integrations: {
                    ...d.integrations,
                    curseforgeApiKey: e.target.value || null,
                  },
                }))
              }
              placeholder="Optional x-api-key for CurseForge v1"
              className="mt-1.5 w-full rounded-xl border border-zinc-200/80 bg-surface-0 px-3 py-2 font-mono text-xs outline-none focus:border-accent dark:border-white/[0.08]"
            />
          </div>
        </div>
      </section>

      {/* Downloads, Performance & Storage */}
      <section className="rounded-2xl border border-zinc-200/80 bg-surface-1 p-5 dark:border-white/[0.06]">
        <h2 className="flex items-center gap-2 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
          <Monitor className="h-4 w-4 text-accent" />
          Downloads, Performance &amp; Directories
        </h2>
        <div className="mt-4 grid grid-cols-1 gap-4 md:grid-cols-2">
          <div>
            <div className="flex justify-between text-xs font-medium text-zinc-600 dark:text-zinc-400">
              <span>Max Concurrent Downloads</span>
              <span className="text-zinc-900 dark:text-zinc-200">
                {draft.downloads.maxConcurrency} streams
              </span>
            </div>
            <input
              type="range"
              min={1}
              max={32}
              value={draft.downloads.maxConcurrency}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  downloads: {
                    ...d.downloads,
                    maxConcurrency: Number(e.target.value),
                  },
                }))
              }
              className="mt-2 w-full accent-accent"
            />
          </div>

          <div>
            <label className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
              Download Speed Limit (KB/s, empty = unlimited)
            </label>
            <input
              type="number"
              min={0}
              step={128}
              value={draft.downloads.bandwidthLimitKbps ?? ""}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  downloads: {
                    ...d.downloads,
                    bandwidthLimitKbps: e.target.value
                      ? Math.max(0, Number(e.target.value))
                      : null,
                  },
                }))
              }
              placeholder="Unlimited"
              className={INPUT_CLASS}
            />
          </div>

          <div>
            <label className="text-xs font-medium text-zinc-600 dark:text-zinc-400">
              Custom Download Cache Location (empty = launcher cache)
            </label>
            <input
              type="text"
              value={draft.downloads.downloadLocation ?? ""}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  downloads: {
                    ...d.downloads,
                    downloadLocation: e.target.value || null,
                  },
                }))
              }
              placeholder={storage.dataDir}
              className={`${INPUT_CLASS} font-mono`}
            />
          </div>

          <label className="flex items-center justify-between rounded-xl border border-zinc-200/70 px-3.5 py-3 text-xs dark:border-white/[0.06]">
            <span className="font-medium text-zinc-700 dark:text-zinc-300">
              Low Background Resource Mode
            </span>
            <input
              type="checkbox"
              checked={draft.performance.lowBackgroundUsage}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  performance: {
                    ...d.performance,
                    lowBackgroundUsage: e.target.checked,
                  },
                }))
              }
              className="h-4 w-4 accent-accent"
            />
          </label>

          <label className="flex items-center justify-between rounded-xl border border-zinc-200/70 px-3.5 py-3 text-xs dark:border-white/[0.06]">
            <span className="font-medium text-zinc-700 dark:text-zinc-300">
              Parallel Hash Verification
            </span>
            <input
              type="checkbox"
              checked={draft.performance.parallelHashVerification}
              onChange={(e) =>
                setDraft((d) => ({
                  ...d,
                  performance: {
                    ...d.performance,
                    parallelHashVerification: e.target.checked,
                  },
                }))
              }
              className="h-4 w-4 accent-accent"
            />
          </label>
        </div>

        <p className="mt-3 text-[11px] leading-relaxed text-zinc-500 dark:text-zinc-400">
          Speed limit, custom download location, parallel hashing, launch on startup and
          close-to-tray are applied immediately after saving. Low Background Resource Mode is
          saved for a future release and is not enforced yet.
        </p>

        <div className="mt-4 rounded-xl bg-surface-0/70 p-3.5 text-xs dark:bg-white/[0.03]">
          <div className="truncate font-mono text-[11px] text-zinc-500 dark:text-zinc-400">
            Data Root: {storage.dataDir}
          </div>
          <div className="mt-3 flex flex-wrap gap-2">
            {(["data", "instances", "logs", "cache"] as DirectoryTarget[]).map(
              (target) => (
                <button
                  key={target}
                  type="button"
                  onClick={() => onOpenDir(target)}
                  className="flex items-center gap-1.5 rounded-lg border border-zinc-200/80 px-2.5 py-1.5 text-xs font-medium capitalize text-zinc-700 transition hover:border-accent/40 dark:border-white/[0.08] dark:text-zinc-300"
                >
                  <FolderOpen className="h-3.5 w-3.5" />
                  Open {target}
                </button>
              )
            )}
          </div>
        </div>
      </section>

      {/* Launcher Updates */}
      <section className="rounded-2xl border border-zinc-200/80 bg-surface-1 p-5 dark:border-white/[0.06]">
        <h2 className="flex items-center gap-2 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
          <RefreshCw className="h-4 w-4 text-accent" />
          Launcher Updates
        </h2>
        <div className="mt-3 flex flex-wrap gap-2">
          <input
            type="text"
            value={updateRepo}
            onChange={(e) =>
              setDraft((d) => ({
                ...d,
                integrations: {
                  ...d.integrations,
                  updateRepo: e.target.value || null,
                },
              }))
            }
            placeholder="owner/repo (GitHub Releases)"
            className="flex-1 min-w-[200px] rounded-xl border border-zinc-200/80 bg-surface-0 px-3 py-2 font-mono text-xs outline-none focus:border-accent dark:border-white/[0.08]"
          />
          <button
            type="button"
            disabled={checkingUpdates || !updateRepo.trim()}
            onClick={async () => {
              setCheckingUpdates(true);
              setUpdateError(null);
              try {
                const res = await launcherApi.checkLauncherUpdates(
                  updateRepo.trim()
                );
                setUpdateResult(res);
              } catch (err) {
                setUpdateError((err as { message: string }).message);
              } finally {
                setCheckingUpdates(false);
              }
            }}
            className="inline-flex items-center gap-1.5 rounded-xl border border-zinc-200/80 px-3.5 py-2 text-xs font-medium hover:border-accent/40 disabled:opacity-50 dark:border-white/[0.08]"
          >
            <RefreshCw
              className={`h-3.5 w-3.5 ${checkingUpdates ? "animate-spin" : ""}`}
            />
            Check Updates
          </button>
        </div>
        {updateError && (
          <p className="mt-2 text-xs text-rose-600 dark:text-rose-400">
            {updateError}
          </p>
        )}
        {updateResult && (
          <p className="mt-2 text-xs text-zinc-600 dark:text-zinc-300">
            Current: v{updateResult.currentVersion} · Latest: v
            {updateResult.latestVersion} —{" "}
            {updateResult.updateAvailable ? (
              <span className="font-semibold text-emerald-600 dark:text-emerald-400">
                Update available
              </span>
            ) : (
              <span>Up to date</span>
            )}
          </p>
        )}
      </section>

      {/* About */}
      <section className="rounded-2xl border border-zinc-200/80 bg-surface-1 p-5 dark:border-white/[0.06]">
        <h2 className="flex items-center gap-2 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
          <Info className="h-4 w-4 text-accent" />
          About
        </h2>
        <div className="mt-3 flex flex-wrap items-center justify-between gap-3 rounded-xl bg-surface-0/70 p-3.5 dark:bg-white/[0.03]">
          <div className="min-w-0">
            <div className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
              Aetheris Launcher
            </div>
            <div className="mt-0.5 text-xs text-zinc-500 dark:text-zinc-400">
              Version {appVersion} · Rust engine, Tauri 2 + React interface
            </div>
          </div>
          <span className="rounded-full bg-accent/15 px-2.5 py-1 text-[11px] font-semibold text-accent">
            v{appVersion}
          </span>
        </div>
        <p className="mt-3 text-[11px] leading-relaxed text-zinc-500 dark:text-zinc-400">
          Instances, settings, logs and the bundled in-game HUD mod live under the
          data root above. Microsoft sign-in tokens are kept in your system
          keyring and never written to the launcher database.
        </p>
      </section>
    </div>
  );
}
