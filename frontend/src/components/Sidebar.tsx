import {
  Boxes,
  ChevronRight,
  Compass,
  FolderArchive,
  Home,
  Loader2,
  PanelLeftClose,
  PanelLeftOpen,
  Server,
  Settings,
  ShieldCheck,
  User,
  UserPlus,
} from "lucide-react";
import launcherIcon from "../assets/aetheris-icon.png";
import type { AccountSummary, NavRoute } from "../types/launcher";

export interface NavItem {
  id: NavRoute;
  label: string;
  icon: typeof Home;
}

/** Platform modifier shown in shortcut hints (the App handler accepts Ctrl or Cmd). */
const MOD_KEY =
  typeof navigator !== "undefined" &&
  /Mac|iPhone|iPad|iPod/i.test(navigator.platform || navigator.userAgent)
    ? "⌘"
    : "Ctrl+";

/** Primary navigation order (also drives the Ctrl/Cmd+1..6 keyboard shortcuts). */
export const NAV_ITEMS: NavItem[] = [
  { id: "home", label: "Home", icon: Home },
  { id: "instances", label: "Instances", icon: Boxes },
  { id: "modpacks", label: "Modpacks", icon: FolderArchive },
  { id: "mods", label: "Mod Browser", icon: Compass },
  { id: "servers", label: "Servers", icon: Server },
  { id: "settings", label: "Settings", icon: Settings },
];

interface SidebarProps {
  activeRoute: NavRoute;
  onSelectRoute: (route: NavRoute) => void;
  compact: boolean;
  onToggleCompact: () => void;
  version: string;
  runningCount: number;
  launching: boolean;
  launchingLabel: string | null;
  accounts: AccountSummary[];
  onOpenAccounts: () => void;
}

function LiveDot({ color = "bg-emerald-400" }: { color?: string }) {
  return (
    <span className="relative flex h-2 w-2 shrink-0">
      <span
        className={`absolute inline-flex h-full w-full animate-ping rounded-full opacity-60 ${color}`}
      />
      <span className={`relative inline-flex h-2 w-2 rounded-full ${color}`} />
    </span>
  );
}

export function Sidebar({
  activeRoute,
  onSelectRoute,
  compact,
  onToggleCompact,
  version,
  runningCount,
  launching,
  launchingLabel,
  accounts,
  onOpenAccounts,
}: SidebarProps) {
  const activeAccount =
    accounts.find((account) => account.isActive) ?? accounts[0] ?? null;
  const isMicrosoftAccount = activeAccount?.accountType === "microsoft";
  const accountStatusLabel = isMicrosoftAccount ? "Microsoft" : "Offline profile";
  const accountStatusTitle = isMicrosoftAccount
    ? "Microsoft account"
    : "Offline profile";

  return (
    <aside
      className={`flex h-full shrink-0 flex-col justify-between border-r border-zinc-200/80 bg-surface-1/90 transition-all duration-200 dark:border-white/[0.06] ${
        compact ? "w-[68px]" : "w-[212px]"
      }`}
    >
      <div className="flex flex-col gap-6 p-3">
        <div
          className={`flex px-1.5 pt-1 ${
            compact
              ? "flex-col items-center gap-2"
              : "items-center justify-between"
          }`}
        >
          <div className="flex items-center gap-2.5 overflow-hidden">
            <div className="flex h-8 w-8 shrink-0 items-center justify-center overflow-hidden rounded-xl bg-accent/15 text-accent ring-1 ring-accent/30">
              <img
                src={launcherIcon}
                alt="Aetheris Launcher"
                className="h-full w-full object-cover"
              />
            </div>
            {!compact && (
              <div className="min-w-0">
                <div className="truncate text-sm font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
                  Aetheris
                </div>
                <div className="text-[11px] text-zinc-500 dark:text-zinc-400">
                  v{version}
                </div>
              </div>
            )}
          </div>
          <button
            type="button"
            onClick={onToggleCompact}
            title={
              compact
                ? `Expand sidebar (${MOD_KEY}B)`
                : `Collapse sidebar (${MOD_KEY}B)`
            }
            aria-label={compact ? "Expand sidebar" : "Collapse sidebar"}
            aria-expanded={!compact}
            className="flex shrink-0 items-center justify-center rounded-lg p-1.5 text-zinc-500 transition hover:bg-zinc-200/60 hover:text-zinc-900 dark:text-zinc-400 dark:hover:bg-white/[0.06] dark:hover:text-zinc-100"
          >
            {compact ? (
              <PanelLeftOpen className="h-4 w-4" />
            ) : (
              <PanelLeftClose className="h-4 w-4" />
            )}
          </button>
        </div>

        <nav className="flex flex-col gap-1" aria-label="Primary navigation">
          {NAV_ITEMS.map((item, index) => {
            const Icon = item.icon;
            const active = activeRoute === item.id;
            const shortcut = `${MOD_KEY}${index + 1}`;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => onSelectRoute(item.id)}
                aria-current={active ? "page" : undefined}
                title={`${item.label} (${shortcut})`}
                className={`group relative flex items-center gap-3 rounded-xl px-3 py-2.5 text-sm font-medium transition-all duration-150 ${
                  active
                    ? "bg-accent/15 text-accent shadow-sm ring-1 ring-accent/25"
                    : "text-zinc-600 hover:bg-zinc-200/50 hover:text-zinc-900 dark:text-zinc-400 dark:hover:bg-white/[0.05] dark:hover:text-zinc-100"
                } ${compact ? "justify-center px-0" : ""}`}
              >
                <Icon className="h-[18px] w-[18px] shrink-0" />
                {!compact && (
                  <span className="flex-1 truncate text-left">{item.label}</span>
                )}
                {item.id === "home" && runningCount > 0 && !compact && (
                  <span className="flex items-center gap-1" title={`${runningCount} game${runningCount === 1 ? "" : "s"} running`}>
                    <LiveDot />
                    <span className="rounded-md bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-emerald-700 dark:text-emerald-300">
                      {runningCount}
                    </span>
                  </span>
                )}
                {item.id === "home" && (runningCount > 0 || launching) && compact && (
                  <span className="absolute right-2 top-2 flex h-2 w-2">
                    <span
                      className={`absolute inline-flex h-full w-full animate-ping rounded-full opacity-60 ${
                        runningCount > 0 ? "bg-emerald-400" : "bg-accent"
                      }`}
                    />
                    <span
                      className={`relative inline-flex h-2 w-2 rounded-full ${
                        runningCount > 0 ? "bg-emerald-400" : "bg-accent"
                      }`}
                    />
                  </span>
                )}
              </button>
            );
          })}
        </nav>
      </div>

      <div className="border-t border-zinc-200/80 p-3 dark:border-white/[0.06]">
        {compact ? (
          <div className="flex flex-col items-center gap-2">
            <button
              type="button"
              onClick={onOpenAccounts}
              aria-label={
                activeAccount ? "Manage accounts" : "Add Microsoft account"
              }
              title={
                activeAccount
                  ? `${activeAccount.username} · ${accountStatusTitle} — manage accounts`
                  : "Add Microsoft account"
              }
              className={`relative mb-1 flex h-9 w-9 items-center justify-center rounded-xl text-xs font-bold transition ${
                activeAccount
                  ? "bg-accent/15 text-accent ring-1 ring-accent/30 hover:bg-accent/25"
                  : "border border-dashed border-zinc-300 text-zinc-500 hover:border-accent/50 hover:bg-accent/10 hover:text-accent dark:border-white/[0.12] dark:text-zinc-400"
              }`}
            >
              {activeAccount ? (
                activeAccount.username.slice(0, 1).toUpperCase()
              ) : (
                <UserPlus className="h-4 w-4" />
              )}
              {activeAccount && (
                <span
                  className={`absolute -bottom-0.5 -right-0.5 h-2.5 w-2.5 rounded-full ring-2 ring-surface-1 ${
                    isMicrosoftAccount ? "bg-emerald-400" : "bg-zinc-400"
                  }`}
                />
              )}
            </button>
            {runningCount > 0 ? (
              <span title={`${runningCount} game${runningCount === 1 ? "" : "s"} running`}>
                <LiveDot />
              </span>
            ) : launching ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin text-accent" />
            ) : null}
            <button
              type="button"
              onClick={onToggleCompact}
              title={`Expand sidebar (${MOD_KEY}B)`}
              aria-label="Expand sidebar"
              className="flex w-full items-center justify-center rounded-xl p-2 text-zinc-500 transition hover:bg-zinc-200/60 hover:text-zinc-900 dark:text-zinc-400 dark:hover:bg-white/[0.06] dark:hover:text-zinc-100"
            >
              <PanelLeftOpen className="h-4 w-4" />
            </button>
          </div>
        ) : (
          <>
            <div className="mb-2 rounded-xl border border-zinc-200/80 bg-zinc-50/70 p-2 dark:border-white/[0.06] dark:bg-white/[0.02]">
              {activeAccount && (
                <button
                  type="button"
                  onClick={onOpenAccounts}
                  title="Manage accounts"
                  className="flex w-full items-center gap-2.5 rounded-lg px-1.5 py-1.5 text-left transition hover:bg-zinc-200/50 dark:hover:bg-white/[0.05]"
                >
                  <span className="relative flex h-8 w-8 shrink-0 items-center justify-center rounded-lg bg-accent/15 text-xs font-bold text-accent ring-1 ring-accent/25">
                    {activeAccount.username.slice(0, 1).toUpperCase()}
                    <span
                      className={`absolute -bottom-0.5 -right-0.5 h-2.5 w-2.5 rounded-full ring-2 ring-surface-1 ${
                        isMicrosoftAccount ? "bg-emerald-400" : "bg-zinc-400"
                      }`}
                    />
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-xs font-semibold text-zinc-800 dark:text-zinc-100">
                      {activeAccount.username}
                    </span>
                    <span className="mt-0.5 flex items-center gap-1 text-[10px] font-medium text-zinc-500 dark:text-zinc-400">
                      {isMicrosoftAccount ? (
                        <ShieldCheck className="h-3 w-3 shrink-0 text-emerald-500" />
                      ) : (
                        <User className="h-3 w-3 shrink-0" />
                      )}
                      <span className="truncate">{accountStatusLabel}</span>
                    </span>
                  </span>
                  <ChevronRight className="h-3.5 w-3.5 shrink-0 text-zinc-400" />
                </button>
              )}
              <button
                type="button"
                onClick={onOpenAccounts}
                className={`flex w-full items-center justify-center gap-1.5 rounded-lg px-2 py-1.5 text-[11px] font-medium transition ${
                  activeAccount
                    ? "mt-1.5 border border-dashed border-zinc-300/80 text-zinc-600 hover:border-accent/40 hover:bg-accent/10 hover:text-accent dark:border-white/[0.08] dark:text-zinc-400"
                    : "bg-accent/10 text-accent ring-1 ring-accent/25 hover:bg-accent/15"
                }`}
              >
                <UserPlus className="h-3.5 w-3.5 shrink-0" />
                Add Microsoft account
              </button>
            </div>
            {launching ? (
              <div className="rounded-xl bg-accent/10 px-3 py-2 text-xs ring-1 ring-accent/25">
                <div className="flex items-center gap-2 font-semibold text-accent">
                  <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin" />
                  Launching…
                </div>
                <div className="mt-0.5 truncate text-[11px] text-zinc-500 dark:text-zinc-400">
                  {launchingLabel ?? "Preparing game"}
                </div>
              </div>
            ) : runningCount > 0 ? (
              <div className="rounded-xl bg-emerald-500/10 px-3 py-2 text-xs ring-1 ring-emerald-500/25">
                <div className="flex items-center gap-2 font-semibold text-emerald-700 dark:text-emerald-300">
                  <LiveDot />
                  <span>
                    {runningCount} game{runningCount === 1 ? "" : "s"} running
                  </span>
                </div>
                <button
                  type="button"
                  onClick={() => onSelectRoute("home")}
                  className="mt-0.5 text-[11px] text-zinc-500 hover:text-accent dark:text-zinc-400"
                >
                  View sessions →
                </button>
              </div>
            ) : (
              <div className="rounded-xl bg-zinc-100/80 px-3 py-2 text-xs text-zinc-500 dark:bg-white/[0.03] dark:text-zinc-400">
                <div className="font-medium text-zinc-700 dark:text-zinc-300">
                  Rust + Tauri 2
                </div>
                <div className="mt-0.5 text-[11px]">Isolated Engine Ready</div>
              </div>
            )}
          </>
        )}
      </div>
    </aside>
  );
}
