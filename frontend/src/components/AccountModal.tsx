import { useEffect, useRef, useState } from "react";
import {
  Check,
  KeyRound,
  Loader2,
  Plus,
  ShieldCheck,
  Trash2,
  User,
  X,
} from "lucide-react";
import { type IpcError, launcherApi } from "../services/launcherApi";
import type { AccountSummary } from "../types/launcher";

interface AccountModalProps {
  accounts: AccountSummary[];
  onSaveMicrosoftClientId: (clientId: string) => Promise<void>;
  onClose: () => void;
  onUpdated: (accounts: AccountSummary[]) => void;
  onError: (msg: string) => void;
}

/** Backend message raised when no Microsoft Entra client ID is configured. */
function isClientIdMissingError(message: string) {
  return /not configured/i.test(message) && /client id/i.test(message);
}

export function AccountModal({
  accounts,
  onSaveMicrosoftClientId,
  onClose,
  onUpdated,
  onError,
}: AccountModalProps) {
  const [busy, setBusy] = useState(false);
  const [offlineName, setOfflineName] = useState("");
  const [browserWaiting, setBrowserWaiting] = useState(false);
  const [signInNotice, setSignInNotice] = useState<string | null>(null);

  // Compact one-field prompt shown only when no Client ID is saved yet.
  const [clientIdPromptOpen, setClientIdPromptOpen] = useState(false);
  const [clientIdInput, setClientIdInput] = useState("");
  const [savingClientId, setSavingClientId] = useState(false);
  const [clientIdError, setClientIdError] = useState<string | null>(null);

  async function refreshList() {
    const list = await launcherApi.listAccounts();
    onUpdated(list);
  }

  /**
   * Browser sign-in: opens Microsoft's sign-in page and waits for the local
   * loopback callback with the authorization code.
   */
  async function handleMicrosoftSignIn() {
    setBusy(true);
    setSignInNotice(null);
    try {
      await launcherApi.beginMicrosoftPkceLogin();
      setBrowserWaiting(true);
      try {
        await launcherApi.finishMicrosoftPkceLogin();
        await refreshList();
      } finally {
        setBrowserWaiting(false);
      }
    } catch (e) {
      const err = e as IpcError;
      if (err.code === "CANCELLED") {
        setSignInNotice("Microsoft sign-in was cancelled.");
      } else if (isClientIdMissingError(err.message)) {
        setClientIdInput("");
        setClientIdError(null);
        setClientIdPromptOpen(true);
      } else {
        onError(err.message);
      }
    } finally {
      setBusy(false);
    }
  }

  async function handleSaveClientId(e: React.FormEvent) {
    e.preventDefault();
    const trimmed = clientIdInput.trim();
    if (!trimmed) {
      setClientIdError("Paste the Application (client) ID first.");
      return;
    }
    setSavingClientId(true);
    setClientIdError(null);
    try {
      await onSaveMicrosoftClientId(trimmed);
      setClientIdPromptOpen(false);
      setClientIdInput("");
      await handleMicrosoftSignIn();
    } catch (err) {
      setClientIdError((err as { message: string }).message);
    } finally {
      setSavingClientId(false);
    }
  }

  async function handleCancelSignIn() {
    try {
      await launcherApi.cancelMicrosoftLogin();
    } catch {
      // The wait will simply continue if cancellation could not be delivered.
    }
  }

  function handleClose() {
    if (browserWaiting) {
      void launcherApi.cancelMicrosoftLogin().catch(() => undefined);
    }
    onClose();
  }

  // Close on Escape and keep the latest close handler reachable from the
  // document-level listener without re-subscribing on every render.
  const closeRef = useRef(handleClose);
  closeRef.current = handleClose;
  useEffect(() => {
    function onKeyDown(e: KeyboardEvent) {
      if (e.key === "Escape") {
        e.preventDefault();
        closeRef.current();
      }
    }
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, []);

  async function handleCreateOffline(e: React.FormEvent) {
    e.preventDefault();
    if (!offlineName.trim()) return;
    setBusy(true);
    try {
      await launcherApi.createOfflineAccount(offlineName.trim());
      setOfflineName("");
      await refreshList();
    } catch (err) {
      onError((err as { message: string }).message);
    } finally {
      setBusy(false);
    }
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 p-4 backdrop-blur-sm"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget && !busy && !savingClientId) handleClose();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="accounts-modal-title"
        className="max-h-[92vh] w-full max-w-lg overflow-y-auto rounded-3xl border border-zinc-200/80 bg-surface-1 p-6 shadow-2xl dark:border-white/[0.08]"
      >
        <div className="flex items-center justify-between">
          <h2
            id="accounts-modal-title"
            className="flex items-center gap-2 text-lg font-semibold text-zinc-900 dark:text-white"
          >
            <User className="h-5 w-5 text-accent" />
            Minecraft Accounts
          </h2>
          <button
            type="button"
            onClick={handleClose}
            className="rounded-lg p-1.5 text-zinc-500 hover:bg-zinc-200/60 dark:text-zinc-400 dark:hover:bg-white/[0.06]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="mt-4 space-y-2 max-h-56 overflow-y-auto">
          {accounts.length === 0 ? (
            <div className="rounded-xl border border-dashed border-zinc-300/70 p-4 text-center text-xs text-zinc-500 dark:border-white/[0.08] dark:text-zinc-400">
              No accounts saved yet. Sign in with Microsoft or add an offline
              testing profile.
            </div>
          ) : (
            accounts.map((acc) => (
              <div
                key={acc.id}
                className={`flex items-center justify-between rounded-xl border px-3.5 py-2.5 text-xs ${
                  acc.isActive
                    ? "border-accent/50 bg-accent/10"
                    : "border-zinc-200/70 bg-surface-0/50 dark:border-white/[0.06]"
                }`}
              >
                <div className="flex items-center gap-2.5">
                  {acc.accountType === "microsoft" ? (
                    <ShieldCheck className="h-4 w-4 text-emerald-400" />
                  ) : (
                    <User className="h-4 w-4 text-amber-400" />
                  )}
                  <div>
                    <div className="font-semibold text-zinc-900 dark:text-zinc-100">
                      {acc.username}
                    </div>
                    <div className="text-[11px] text-zinc-500 dark:text-zinc-400">
                      {acc.accountType === "microsoft"
                        ? "Microsoft (Verified)"
                        : "Offline (Local Testing Only)"}
                    </div>
                  </div>
                </div>

                <div className="flex items-center gap-2">
                  {acc.isActive ? (
                    <span className="inline-flex items-center gap-1 rounded-lg bg-accent/20 px-2 py-1 text-[11px] font-semibold text-accent">
                      <Check className="h-3 w-3" />
                      Active
                    </span>
                  ) : (
                    <button
                      type="button"
                      disabled={busy}
                      onClick={async () => {
                        await launcherApi.switchAccount(acc.id);
                        await refreshList();
                      }}
                      className="inline-flex items-center gap-1 rounded-lg border border-zinc-200/80 px-2.5 py-1 text-[11px] font-medium hover:border-accent/50 dark:border-white/[0.08]"
                    >
                      <Check className="h-3 w-3" />
                      Use
                    </button>
                  )}
                  <button
                    type="button"
                    disabled={busy}
                    onClick={async () => {
                      await launcherApi.removeAccount(acc.id);
                      await refreshList();
                    }}
                    className="rounded-lg p-1.5 text-zinc-400 hover:bg-rose-500/15 hover:text-rose-400"
                    title="Remove account"
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            ))
          )}
        </div>

        {/* Microsoft sign-in: browser PKCE with local loopback callback */}
        <button
          type="button"
          disabled={busy || savingClientId}
          onClick={handleMicrosoftSignIn}
          className="mt-5 flex w-full items-center justify-center gap-2 rounded-xl bg-accent px-4 py-3 text-sm font-semibold text-white transition hover:brightness-110 disabled:opacity-60"
        >
          {busy ? (
            <Loader2 className="h-4 w-4 animate-spin" />
          ) : (
            <KeyRound className="h-4 w-4" />
          )}
          {browserWaiting ? "Waiting for Microsoft sign-in…" : "Sign in with Microsoft"}
        </button>
        <p className="mt-2 text-center text-[11px] leading-relaxed text-zinc-500 dark:text-zinc-400">
          Opens the Microsoft sign-in page in your browser and returns here once
          you&apos;ve signed in — use your normal Microsoft account that owns
          Minecraft.
        </p>

        {clientIdPromptOpen && (
          <form
            onSubmit={handleSaveClientId}
            className="mt-3 rounded-xl border border-accent/30 bg-accent/5 p-3"
          >
            <div className="flex items-center justify-between gap-2">
              <span className="text-[11px] font-semibold text-zinc-900 dark:text-zinc-100">
                One-time Client ID
              </span>
              <button
                type="button"
                onClick={() => setClientIdPromptOpen(false)}
                title="Close"
                className="rounded-md p-0.5 text-zinc-500 hover:bg-zinc-200/60 dark:text-zinc-400 dark:hover:bg-white/[0.06]"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </div>
            <p className="mt-1 text-[11px] leading-relaxed text-zinc-500 dark:text-zinc-400">
              Microsoft requires every launcher to have its own free Entra app
              ID. It&apos;s not an account or a subscription — you still sign in
              with your normal Minecraft Microsoft account.
            </p>
            <div className="mt-2 flex gap-2">
              <input
                type="text"
                value={clientIdInput}
                onChange={(e) => setClientIdInput(e.target.value)}
                placeholder="Application (client) ID"
                spellCheck={false}
                autoComplete="off"
                className="min-w-0 flex-1 rounded-lg border border-zinc-200/80 bg-surface-0 px-2.5 py-1.5 font-mono text-[11px] outline-none focus:border-accent dark:border-white/[0.08]"
              />
              <button
                type="submit"
                disabled={savingClientId || busy}
                className="inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-accent px-3 py-1.5 text-[11px] font-semibold text-white transition hover:brightness-110 disabled:opacity-50"
              >
                {savingClientId && (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                )}
                Save &amp; sign in
              </button>
            </div>
            {clientIdError && (
              <div className="mt-2 rounded-lg border border-rose-500/30 bg-rose-500/10 px-2.5 py-1.5 text-[11px] text-rose-700 dark:text-rose-300">
                {clientIdError}
              </div>
            )}
          </form>
        )}

        {browserWaiting && (
          <div className="mt-3 flex items-center justify-between gap-2 rounded-xl border border-accent/30 bg-accent/10 px-3 py-2.5 text-[11px]">
            <span className="inline-flex items-center gap-1.5 text-accent">
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
              Complete sign-in in your browser…
            </span>
            <button
              type="button"
              onClick={handleCancelSignIn}
              className="inline-flex items-center gap-1 font-medium text-zinc-500 transition hover:text-rose-500 dark:text-zinc-400 dark:hover:text-rose-300"
            >
              <X className="h-3.5 w-3.5" />
              Cancel
            </button>
          </div>
        )}

        {signInNotice && (
          <div className="mt-2 rounded-lg border border-zinc-300/70 bg-zinc-100/70 px-3 py-2 text-[11px] text-zinc-600 dark:border-white/[0.08] dark:bg-white/[0.03] dark:text-zinc-300">
            {signInNotice}
          </div>
        )}

        {/* Offline Testing Profile */}
        <form
          onSubmit={handleCreateOffline}
          className="mt-4 flex gap-2 border-t border-zinc-200/70 pt-4 dark:border-white/[0.06]"
        >
          <input
            type="text"
            value={offlineName}
            onChange={(e) => setOfflineName(e.target.value)}
            placeholder="Offline testing username..."
            className="flex-1 rounded-xl border border-zinc-200/80 bg-surface-0 px-3 py-2 text-xs outline-none focus:border-accent dark:border-white/[0.08]"
          />
          <button
            type="submit"
            disabled={busy}
            className="inline-flex items-center gap-1.5 rounded-xl border border-zinc-200/80 px-3.5 py-2 text-xs font-medium text-zinc-700 hover:border-accent/40 dark:border-white/[0.08] dark:text-zinc-200"
          >
            <Plus className="h-3.5 w-3.5" />
            Add Offline
          </button>
        </form>
      </div>
    </div>
  );
}
