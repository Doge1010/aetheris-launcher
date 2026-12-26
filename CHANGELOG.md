# Changelog

All notable changes to Aetheris Launcher. The launcher and the bundled Fabric client mod (`client-mod/`) are versioned separately.

## Launcher 1.0.0 — 2026-12-26

First stable release of the launcher (Rust workspace + Tauri 2 shell + React frontend).

### Fixed
- **Stop button reported "Crashed (-1)"**: `ProcessManager::stop` now flags the process as intentionally stopped before killing it, so the exit watcher reports `Terminated` instead of a crash. Covered by a new unit test.
- **Double launch of the same game**: `launch_instance` and `launch_vanilla` now refuse to start a second copy while a game with the same tracked id is still running (prevents two JVMs sharing one `.minecraft` directory).
- **Home selected instance could go stale** when the selected instance was renamed, deleted or imported; it now re-validates and falls back to the default instance, the first instance, or vanilla.
- **Recently Played avatars** now render image icon URLs (`http(s)://`, `data:image/`) like the Instances page, instead of always showing an initial.
- **Accounts modal accessibility**: closes on Escape and backdrop click, and exposes `role="dialog"` / `aria-modal`.
- **Phase 7 roadmap note** no longer claims a toast/download-queue drawer that does not exist.
- **Missing modpack logos**: instances installed without a stored icon (for example older installs) now get their modpack logo backfilled automatically on startup (`resolve_instance_icons` resolves the project icon from Modrinth/CurseForge for icon-less modpack instances only, stores it, and patches the UI live). User-chosen icons are never overwritten.
- **Stuck "Installing mods" banner**: the Rust progress bridge now emits `download-progress-end` (carrying the operation label) when the command's progress channel closes, and the UI clears the matching banner instead of leaving it at 100% forever.
- **Collapsed sidebar could not be expanded**: the compact sidebar now shows the expand toggle right under the logo at the top (in addition to the footer button), and `Ctrl+B` / `Cmd+B` toggles the sidebar from anywhere outside text fields.
- **Delayed "not installed" state after uninstalling**: uninstalling a mod/modpack mod/content now drops it from the installed list and hides the stale folder match immediately, and refetches in the background; the Mods tab toggle/remove and the Mod Browser installed list also update optimistically before their refresh lands.

### Added
- **Branded startup splash** with the launcher icon, a spinner and an indeterminate progress bar; it now stays on screen for at least 2.6 seconds (or until the Rust engine finishes booting) instead of flashing.
- **Error boundary** around the React app: a render error shows a reload card instead of a blank window (running games keep being supervised by the Rust engine).
- **Settings → About** card with the real launcher version.
- **Platform-aware shortcut hints** in the sidebar (`⌘` on macOS, `Ctrl+` elsewhere).

### Changed
- Launcher version bumped to **1.0.0** (`Cargo.toml`, `src-tauri/tauri.conf.json`, `frontend/package.json` and lockfile). Client mod version is independent (0.9.5 in this release).

## Client mod 0.9.5 — 2026-12-26

### Fixed
- **HUD Ping and Server Stats** now query the server with a real Server List Ping every 5 seconds (SRV-aware, status + ping/pong round trip) instead of trusting the tab list. Falls back to tab-list latency and player count until the first reply.

### Earlier
- See `docs/ROADMAP.md` for the full history (launcher features and client mod 0.1.0 → 0.9.4).
