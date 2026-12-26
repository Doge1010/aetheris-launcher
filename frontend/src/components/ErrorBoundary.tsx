import { Component, type ErrorInfo, type ReactNode } from "react";
import { AlertTriangle, RotateCcw } from "lucide-react";

interface ErrorBoundaryProps {
  children: ReactNode;
}

interface ErrorBoundaryState {
  error: Error | null;
}

/**
 * Last line of defence for the React tree: a render error in any page used to
 * unmount the whole app and leave a blank window. Show the message with a way
 * to reload the webview instead.
 */
export class ErrorBoundary extends Component<
  ErrorBoundaryProps,
  ErrorBoundaryState
> {
  state: ErrorBoundaryState = { error: null };

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("Aetheris Launcher UI error:", error, info);
  }

  render() {
    const { error } = this.state;
    if (!error) return this.props.children;
    return (
      <div className="flex h-screen w-screen items-center justify-center bg-surface-0 p-6">
        <div className="max-w-md rounded-2xl border border-rose-500/30 bg-surface-1 p-6 text-center">
          <AlertTriangle className="mx-auto h-8 w-8 text-rose-400" />
          <h1 className="mt-3 text-base font-semibold text-zinc-900 dark:text-white">
            Something went wrong
          </h1>
          <p className="mt-2 break-words text-xs text-zinc-500 dark:text-zinc-400">
            {error.message || "The launcher interface hit an unexpected error."}
          </p>
          <p className="mt-2 text-[11px] text-zinc-400 dark:text-zinc-500">
            Running games are not affected — the Rust engine keeps supervising
            them in the background.
          </p>
          <button
            type="button"
            onClick={() => window.location.reload()}
            className="mt-4 inline-flex items-center gap-2 rounded-xl bg-accent px-4 py-2 text-xs font-semibold text-white transition hover:brightness-110"
          >
            <RotateCcw className="h-3.5 w-3.5" />
            Reload interface
          </button>
        </div>
      </div>
    );
  }
}
