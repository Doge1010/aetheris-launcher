import { useCallback, useEffect, useState } from "react";
import { Activity, Boxes, Check, Loader2, Pencil, Play, Plus, Trash2, X } from "lucide-react";
import { launcherApi } from "../services/launcherApi";
import type {
  InstanceSummary,
  NavFocus,
  NavRoute,
  SavedServer,
  ServerPingStatus,
} from "../types/launcher";

interface ServersPageProps {
  servers: SavedServer[];
  instances: InstanceSummary[];
  launching: boolean;
  launchingServerId: string | null;
  onJoinServer: (serverId: string, instanceId: string, address: string) => void;
  onNavigate: (route: NavRoute, focus?: NavFocus) => void;
  onRefresh: () => Promise<void>;
  onError: (msg: string) => void;
}

const INPUT =
  "rounded-xl border border-zinc-200/80 bg-surface-0 px-3 py-2 text-xs outline-none focus:border-accent dark:border-white/[0.08]";

export function ServersPage({
  servers,
  instances,
  launching,
  launchingServerId,
  onJoinServer,
  onNavigate,
  onRefresh,
  onError,
}: ServersPageProps) {
  const [editId, setEditId] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [address, setAddress] = useState("");
  const [description, setDescription] = useState("");
  const [icon, setIcon] = useState("");
  const [instanceId, setInstanceId] = useState(instances[0]?.id ?? "");
  const [statuses, setStatuses] = useState<Record<string, ServerPingStatus>>({});
  const [pingingId, setPingingId] = useState<string | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  function resetForm() {
    setEditId(null);
    setName("");
    setAddress("");
    setDescription("");
    setIcon("");
  }

  const pingAll = useCallback(async () => {
    await Promise.all(
      servers.map(async (srv) => {
        try {
          const res = await launcherApi.pingServer(srv.address);
          setStatuses((prev) => ({ ...prev, [srv.id]: res }));
        } catch {
          // Individual ping failures are represented by the backend status object.
        }
      })
    );
  }, [servers]);

  useEffect(() => {
    void pingAll();
  }, [pingAll]);

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    setBusy(true);
    try {
      await launcherApi.saveServer({
        id: editId,
        name: name.trim(),
        address: address.trim(),
        description: description.trim(),
        icon: icon.trim() || null,
        instanceId: instanceId || null,
      });
      resetForm();
      await onRefresh();
    } catch (err) {
      onError((err as { message: string }).message);
    } finally {
      setBusy(false);
    }
  }

  function startEdit(srv: SavedServer) {
    setEditId(srv.id);
    setName(srv.name);
    setAddress(srv.address);
    setDescription(srv.description);
    setIcon(srv.icon ?? "");
    setInstanceId(srv.instanceId ?? instances[0]?.id ?? "");
  }

  async function handlePing(srv: SavedServer) {
    setPingingId(srv.id);
    try {
      const res = await launcherApi.pingServer(srv.address);
      setStatuses((prev) => ({ ...prev, [srv.id]: res }));
    } catch (err) {
      onError((err as { message: string }).message);
    } finally {
      setPingingId(null);
    }
  }

  return (
    <div className="mx-auto flex max-w-4xl flex-col gap-6 p-6 md:p-8">
      <header>
        <h1 className="text-2xl font-semibold tracking-tight text-zinc-900 dark:text-white">
          Saved Servers
        </h1>
        <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
          Live Minecraft Server List Ping (SLP) latency, player counts, and one-click server join
        </p>
      </header>

      {instances.length === 0 && (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-amber-500/30 bg-amber-500/10 px-4 py-2.5 text-xs text-amber-700 dark:text-amber-300">
          <span>
            Joining a server launches the game through a Minecraft instance.
            Create one first to enable Join.
          </span>
          <button
            type="button"
            onClick={() => onNavigate("instances")}
            className="inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 font-semibold text-white"
          >
            <Boxes className="h-3.5 w-3.5" />
            Open Instances
          </button>
        </div>
      )}

      <form
        onSubmit={handleSubmit}
        className="grid grid-cols-1 gap-3 rounded-2xl border border-zinc-200/80 bg-surface-1 p-4 md:grid-cols-4 dark:border-white/[0.06]"
      >
        <input
          type="text"
          required
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="Server Name"
          className={INPUT}
        />
        <input
          type="text"
          required
          value={address}
          onChange={(e) => setAddress(e.target.value)}
          placeholder="mc.example.net:25565"
          className={`${INPUT} font-mono`}
        />
        <select
          value={instanceId}
          onChange={(e) => setInstanceId(e.target.value)}
          className={INPUT}
        >
          <option value="">Any Instance</option>
          {instances.map((i) => (
            <option key={i.id} value={i.id}>
              {i.name}
            </option>
          ))}
        </select>
        <input
          type="text"
          value={icon}
          onChange={(e) => setIcon(e.target.value)}
          placeholder="Icon (emoji / 1–2 chars)"
          maxLength={4}
          className={INPUT}
        />
        <input
          type="text"
          value={description}
          onChange={(e) => setDescription(e.target.value)}
          placeholder="Optional description"
          className={`${INPUT} md:col-span-3`}
        />
        <div className="flex gap-2">
          <button
            type="submit"
            disabled={busy}
            className="flex flex-1 items-center justify-center gap-1.5 rounded-xl bg-accent px-4 py-2 text-xs font-semibold text-white disabled:opacity-50"
          >
            {editId ? <Pencil className="h-3.5 w-3.5" /> : <Plus className="h-3.5 w-3.5" />}
            {editId ? "Save Changes" : "Add Server"}
          </button>
          {editId && (
            <button
              type="button"
              onClick={resetForm}
              title="Cancel edit"
              className="rounded-xl border border-zinc-200/80 px-2.5 py-2 text-xs dark:border-white/[0.08]"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          )}
        </div>
      </form>

      <div className="space-y-3">
        {servers.length === 0 ? (
          <div className="rounded-2xl border border-dashed border-zinc-300/70 p-8 text-center text-xs text-zinc-500 dark:border-white/[0.08]">
            No servers saved yet. Add one above to track its status and join with a single click.
          </div>
        ) : (
          servers.map((srv) => {
            const ping = statuses[srv.id];
            const favicon =
              ping?.favicon ??
              (srv.icon && srv.icon.startsWith("data:image") ? srv.icon : null);
            const joinTarget =
              instances.find((i) => i.id === (srv.instanceId ?? instances[0]?.id)) ??
              null;
            const joining = launching && launchingServerId === srv.id;
            return (
              <div
                key={srv.id}
                className="flex flex-wrap items-center justify-between gap-4 rounded-2xl border border-zinc-200/80 bg-surface-1 p-4 dark:border-white/[0.06]"
              >
                <div className="flex min-w-0 items-center gap-3">
                  {favicon ? (
                    <img
                      src={favicon}
                      alt=""
                      className="h-10 w-10 shrink-0 rounded-lg object-cover"
                    />
                  ) : (
                    <span className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl bg-accent/15 text-sm font-bold text-accent">
                      {srv.icon && srv.icon.length <= 2
                        ? srv.icon
                        : srv.name.slice(0, 1).toUpperCase()}
                    </span>
                  )}
                  <div className="min-w-0">
                    <div className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                      {srv.name}
                    </div>
                    <div className="font-mono text-xs text-zinc-500">
                      {srv.address}
                    </div>
                    {srv.description && (
                      <div className="mt-0.5 text-xs text-zinc-500 dark:text-zinc-400">
                        {srv.description}
                      </div>
                    )}
                    {ping && (
                      <div className="mt-1 text-xs">
                        {ping.online ? (
                          <span className="text-emerald-600 dark:text-emerald-400">
                            Online · {ping.playersOnline ?? 0}/{ping.playersMax ?? 0} players ·{" "}
                            {ping.latencyMs ?? "?"} ms
                            {ping.versionName ? ` · ${ping.versionName}` : ""}
                            {ping.motd ? ` · ${ping.motd}` : ""}
                          </span>
                        ) : (
                          <span className="text-rose-600 dark:text-rose-400">
                            Offline ({ping.error ?? "Unreachable"})
                          </span>
                        )}
                      </div>
                    )}
                    <div className="mt-0.5 text-[11px] text-zinc-500">
                      {joinTarget
                        ? `Joins with ${joinTarget.name} (${joinTarget.mcVersion} · ${joinTarget.modLoader})`
                        : "No instance associated yet"}
                      {srv.lastPlayedAt
                        ? ` · last played ${new Date(srv.lastPlayedAt).toLocaleString()}`
                        : ""}
                    </div>
                  </div>
                </div>

                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    disabled={pingingId === srv.id}
                    onClick={() => handlePing(srv)}
                    className="inline-flex items-center gap-1.5 rounded-xl border border-zinc-200/80 px-3 py-2 text-xs disabled:opacity-50 dark:border-white/[0.08]"
                  >
                    <Activity className="h-3.5 w-3.5" />
                    {pingingId === srv.id ? "Pinging..." : "Ping"}
                  </button>
                  <button
                    type="button"
                    onClick={() => startEdit(srv)}
                    title="Edit server"
                    className="rounded-xl border border-zinc-200/80 p-2 text-zinc-500 hover:text-accent dark:border-white/[0.08]"
                  >
                    <Pencil className="h-3.5 w-3.5" />
                  </button>
                  <button
                    type="button"
                    disabled={launching || !joinTarget}
                    aria-busy={joining}
                    title={
                      !joinTarget
                        ? "Create an instance first"
                        : launching && !joining
                          ? "Another launch is already in progress"
                          : `Launch ${joinTarget.name} and join ${srv.address}`
                    }
                    onClick={() => {
                      if (!joinTarget) return;
                      onJoinServer(srv.id, joinTarget.id, srv.address);
                    }}
                    className="inline-flex items-center gap-1.5 rounded-xl bg-accent px-3.5 py-2 text-xs font-semibold text-white transition hover:brightness-110 disabled:cursor-wait disabled:opacity-50"
                  >
                    {joining ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <Play className="h-3.5 w-3.5 fill-current" />
                    )}
                    {joining ? "Joining..." : "Join"}
                  </button>
                  {confirmDeleteId === srv.id ? (
                    <button
                      type="button"
                      onClick={async () => {
                        try {
                          await launcherApi.deleteServer(srv.id);
                          setConfirmDeleteId(null);
                          await onRefresh();
                        } catch (err) {
                          onError((err as { message: string }).message);
                        }
                      }}
                      className="inline-flex items-center gap-1.5 rounded-xl bg-rose-600 px-3 py-2 text-xs font-semibold text-white"
                    >
                      <Check className="h-3.5 w-3.5" />
                      Confirm
                    </button>
                  ) : (
                    <button
                      type="button"
                      title="Remove server"
                      onClick={() => setConfirmDeleteId(srv.id)}
                      className="rounded-xl p-2 text-zinc-400 hover:text-rose-400"
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                    </button>
                  )}
                </div>
              </div>
            );
          })
        )}
      </div>
    </div>
  );
}
