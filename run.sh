#!/usr/bin/env bash
# Runs Aetheris Launcher from source.
#
# The debug desktop shell loads the UI from the Vite dev server at
# http://localhost:1420, so this script starts Vite (if it is not already
# running), waits for it to answer, then starts the Tauri app. When the app
# exits, the dev server it started is stopped again.
#
# Any extra arguments are passed to `cargo run`.
set -euo pipefail
cd "$(dirname "$0")"

# Register the desktop entry and app icons (idempotent) so the taskbar/dock shows the Aetheris
# icon instead of a generic one on Wayland desktops.
if [ -x ./install-desktop.sh ]; then
  ./install-desktop.sh --quiet || true
fi

# Fall back to a user-local Node.js install when npm is not on PATH.
if ! command -v npm >/dev/null 2>&1 && [ -x "$HOME/.local/node/bin/npm" ]; then
  export PATH="$HOME/.local/node/bin:$PATH"
fi
if ! command -v npm >/dev/null 2>&1; then
  echo "error: npm was not found. Install Node.js 18+ to run the frontend dev server." >&2
  exit 1
fi

if [ ! -d frontend/node_modules ]; then
  echo "==> Installing frontend dependencies"
  npm --prefix frontend install
fi

VITE_URL="http://localhost:1420/"
VITE_PID=""
cleanup() {
  if [ -n "$VITE_PID" ]; then
    kill "$VITE_PID" 2>/dev/null || true
    wait "$VITE_PID" 2>/dev/null || true
  fi
}
trap cleanup EXIT

if ! curl -fsS -o /dev/null "$VITE_URL" 2>/dev/null; then
  echo "==> Starting Vite dev server on $VITE_URL"
  npm --prefix frontend run dev -- --port 1420 --strictPort >/tmp/aetheris-vite.log 2>&1 &
  VITE_PID=$!
  ready=0
  for _ in $(seq 1 75); do
    if curl -fsS -o /dev/null "$VITE_URL" 2>/dev/null; then
      ready=1
      break
    fi
    if ! kill -0 "$VITE_PID" 2>/dev/null; then
      break
    fi
    sleep 0.2
  done
  if [ "$ready" -ne 1 ]; then
    echo "error: Vite dev server did not start. Log follows:" >&2
    cat /tmp/aetheris-vite.log >&2 || true
    exit 1
  fi
else
  echo "==> Using already-running Vite dev server on $VITE_URL"
fi

echo "==> Starting Aetheris Launcher (cargo run)"
cargo run --manifest-path src-tauri/Cargo.toml "$@"
