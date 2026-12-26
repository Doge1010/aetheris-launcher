#!/usr/bin/env bash
# Registers Aetheris Launcher with the desktop environment: installs the app icon into the
# user's hicolor icon theme and writes ~/.local/share/applications/aetheris-launcher.desktop.
#
# Wayland compositors (KDE Plasma, GNOME) do not use the icon a window sets on itself; they
# match the window's app_id ("aetheris-launcher", the binary's name) against a .desktop file
# and look up the icon named by its Icon= key. Without that file the taskbar/dock falls back to
# a generic icon. Safe to re-run; run.sh calls it automatically before starting the app.
#
# Usage: ./install-desktop.sh [--quiet]
#   AETHERIS_EXEC=/path/to/command ./install-desktop.sh   # command the menu entry runs
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
QUIET=0
if [ "${1:-}" = "--quiet" ]; then
  QUIET=1
fi

DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
ICONS="$DATA/icons/hicolor"
APPS="$DATA/applications"
DESKTOP="$APPS/aetheris-launcher.desktop"
EXEC_CMD="${AETHERIS_EXEC:-$ROOT/run.sh}"

log() {
  if [ "$QUIET" -eq 0 ]; then
    echo "$@"
  fi
}

changed=0

# --- icons: copy the brand PNGs into the hicolor theme under the app's icon name.
install_icon() {
  local src="$1" size="$2" dst
  # (dst is resolved on its own line: `local` expands all right-hand sides before assigning.)
  dst="$ICONS/${size}x${size}/apps/aetheris-launcher.png"
  if [ ! -f "$src" ]; then
    return 0
  fi
  mkdir -p "$(dirname "$dst")"
  if ! cmp -s "$src" "$dst"; then
    cp "$src" "$dst"
    changed=1
    log "==> Installed ${size}x${size} icon"
  fi
}
install_icon "$ROOT/src-tauri/icons/32x32.png" 32
install_icon "$ROOT/src-tauri/icons/128x128.png" 128
install_icon "$ROOT/src-tauri/icons/icon.png" 256

# --- desktop entry. Exec is a command line, so a path containing spaces is quoted and escaped;
# Path is a plain string value.
exec_escaped="$(printf '%s' "$EXEC_CMD" | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g' -e 's/`/\\`/g' -e 's/\$/\\$/g')"
TMP="$(mktemp)"
trap 'rm -f "$TMP"' EXIT
cat >"$TMP" <<EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=Aetheris Launcher
GenericName=Minecraft Launcher
Comment=Modern lightweight Minecraft: Java Edition launcher
Exec="$exec_escaped"
Path=$ROOT
Icon=aetheris-launcher
Terminal=false
Categories=Game;
Keywords=minecraft;launcher;aetheris;
StartupNotify=true
StartupWMClass=aetheris-launcher
EOF
mkdir -p "$APPS"
if ! cmp -s "$TMP" "$DESKTOP"; then
  install -m 0644 "$TMP" "$DESKTOP"
  changed=1
  log "==> Wrote $DESKTOP"
fi

# --- refresh the desktop and icon caches so the change shows up without logging out.
if [ -d "$ICONS" ] && command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -f -t -q "$ICONS" >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q "$APPS" >/dev/null 2>&1 || true
fi
if command -v kbuildsycoca6 >/dev/null 2>&1; then
  kbuildsycoca6 >/dev/null 2>&1 || true
elif command -v kbuildsycoca5 >/dev/null 2>&1; then
  kbuildsycoca5 >/dev/null 2>&1 || true
fi

if [ "$changed" -eq 0 ]; then
  log "==> Desktop entry and icons are up to date"
fi
