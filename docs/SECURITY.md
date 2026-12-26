# Security Design & Review

## Credential & Token Hygiene
- Microsoft OAuth refresh tokens and Minecraft bearer tokens are stored in the OS keyring (`keyring`: Linux Secret Service, Windows Credential Manager, macOS Keychain) and are never persisted in SQLite or logged to stdout/stderr.
- No OAuth client secrets or CurseForge API keys are committed to source control. The Microsoft Application (client) ID embedded as the default is the public native-app ID Prism Launcher ships with (public clients have no secret); `AETHERIS_MS_CLIENT_ID` can override it, and a user-supplied CurseForge key is read from settings/environment at runtime.
- Offline accounts are explicitly labeled `offline` / local testing only and never bypass Microsoft ownership verification.

## Download & Archive Integrity
- All downloaded Minecraft JARs, libraries, assets, and verified Modrinth mods write to `.part` staging files and undergo SHA-1/SHA-256 verification before atomic rename.
- Archive extraction for `.mrpack`, CurseForge zips, instance imports, native libraries, and Java archives rejects path traversal (`..`, absolute paths) using `Component::Normal` / `enclosed_name()`.
- Instance file deletion and mod toggling restrict names to single file-name components inside managed subdirectories.

## Tauri 2 Least-Privilege Surface
- `src-tauri/capabilities/default.json` grants only `core:default`, `event`, `window`, `app`, and `opener` permissions.
- `open_launcher_directory` and `open_instance_directory` restrict target directories to closed enums/allowlisted subfolders.
- Frontend CSP blocks inline scripts and arbitrary remote script execution.

## Third-Party Platform Compliance
- Modrinth API v2 requests include a custom identifying `User-Agent`.
- CurseForge files with `downloadUrl == null` are never scraped or bypassed; they are surfaced clearly for manual browser download.
- The companion Fabric client mod (`client-mod/`) contains only server-compliant HUD and utility features.
