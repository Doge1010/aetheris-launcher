//! Cross-platform "launch the launcher on system startup" registration.
//!
//! - Linux: XDG autostart desktop entry (`$XDG_CONFIG_HOME/autostart/aetheris-launcher.desktop`).
//! - Windows: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value `AetherisLauncher`.
//! - macOS: LaunchAgent plist (`~/Library/LaunchAgents/dev.aetheris.launcher.plist`).
//!
//! No credentials or tokens are involved; only the path of the installed launcher executable.

use std::path::{Path, PathBuf};

/// Enables or disables automatic launch of the current executable at user login.
pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|err| format!("Cannot resolve launcher executable: {err}"))?;
    let root = platforms::autostart_root()?;
    platforms::apply(enabled, &exe, &root)
}

/// Applies the autostart entry using an explicit executable and configuration root.
/// Exposed for tests so they never touch the real user configuration directory.
pub fn set_enabled_with(enabled: bool, exe: &Path, root: PathBuf) -> Result<(), String> {
    platforms::apply(enabled, exe, &root)
}

#[cfg(target_os = "linux")]
mod platforms {
    use super::*;
    use std::fs;

    const APP_NAME: &str = "Aetheris Launcher";
    const DESKTOP_FILE: &str = "aetheris-launcher.desktop";

    /// Returns the XDG configuration root (`$XDG_CONFIG_HOME` or `~/.config`).
    pub fn autostart_root() -> Result<PathBuf, String> {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            return Ok(PathBuf::from(xdg));
        }
        let home = std::env::var_os("HOME").ok_or_else(|| "HOME is not set".to_string())?;
        Ok(PathBuf::from(home).join(".config"))
    }

    pub fn apply(enabled: bool, exe: &Path, root: &Path) -> Result<(), String> {
        let dir = root.join("autostart");
        let file = dir.join(DESKTOP_FILE);
        if enabled {
            fs::create_dir_all(&dir)
                .map_err(|err| format!("Cannot create {}: {err}", dir.display()))?;
            fs::write(&file, desktop_entry(exe))
                .map_err(|err| format!("Cannot write {}: {err}", file.display()))?;
        } else if file.exists() {
            fs::remove_file(&file)
                .map_err(|err| format!("Cannot remove {}: {err}", file.display()))?;
        }
        Ok(())
    }

    fn desktop_entry(exe: &Path) -> String {
        let exec = quote_desktop_exec(&exe.to_string_lossy());
        format!(
            "[Desktop Entry]\nType=Application\nName={APP_NAME}\nComment=Launch {APP_NAME} at login\nExec={exec}\nTerminal=false\nX-GNOME-Autostart-enabled=true\nX-Aetheris-Managed=true\n"
        )
    }

    /// Quotes an executable path according to the freedesktop Exec key rules.
    fn quote_desktop_exec(value: &str) -> String {
        let mut out = String::with_capacity(value.len() + 2);
        out.push('"');
        for ch in value.chars() {
            if matches!(ch, '"' | '`' | '$' | '\\') {
                out.push('\\');
            }
            out.push(ch);
        }
        out.push('"');
        out
    }
}

#[cfg(target_os = "windows")]
mod platforms {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const VALUE_NAME: &str = "AetherisLauncher";
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// Registry based; no configuration root is needed.
    pub fn autostart_root() -> Result<PathBuf, String> {
        Ok(PathBuf::new())
    }

    pub fn apply(enabled: bool, exe: &Path, _root: &Path) -> Result<(), String> {
        let exe = exe.to_string_lossy().into_owned();
        let mut cmd = Command::new("reg");
        if enabled {
            cmd.args([
                "add", RUN_KEY, "/v", VALUE_NAME, "/t", "REG_SZ", "/d", &exe, "/f",
            ]);
        } else {
            cmd.args(["delete", RUN_KEY, "/v", VALUE_NAME, "/f"]);
        }
        let output = cmd
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|err| format!("Failed to run reg.exe: {err}"))?;
        // Deleting a value that does not exist returns a non-zero exit code; that is fine.
        if enabled && !output.status.success() {
            return Err(format!(
                "reg.exe failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod platforms {
    use super::*;
    use std::fs;

    const PLIST_FILE: &str = "dev.aetheris.launcher.plist";

    /// Returns `~/Library/LaunchAgents`.
    pub fn autostart_root() -> Result<PathBuf, String> {
        let home = std::env::var_os("HOME").ok_or_else(|| "HOME is not set".to_string())?;
        Ok(PathBuf::from(home).join("Library").join("LaunchAgents"))
    }

    pub fn apply(enabled: bool, exe: &Path, root: &Path) -> Result<(), String> {
        let file = root.join(PLIST_FILE);
        if enabled {
            fs::create_dir_all(root)
                .map_err(|err| format!("Cannot create {}: {err}", root.display()))?;
            fs::write(&file, launch_agent_plist(exe))
                .map_err(|err| format!("Cannot write {}: {err}", file.display()))?;
        } else if file.exists() {
            fs::remove_file(&file)
                .map_err(|err| format!("Cannot remove {}: {err}", file.display()))?;
        }
        Ok(())
    }

    fn launch_agent_plist(exe: &Path) -> String {
        let exe_xml = xml_escape(&exe.to_string_lossy());
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\">\n\
             <dict>\n\
             \t<key>Label</key><string>dev.aetheris.launcher</string>\n\
             \t<key>ProgramArguments</key><array><string>{exe_xml}</string></array>\n\
             \t<key>RunAtLoad</key><true/>\n\
             \t<key>ProcessType</key><string>Interactive</string>\n\
             </dict>\n\
             </plist>\n"
        )
    }

    fn xml_escape(value: &str) -> String {
        value
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;")
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
mod platforms {
    use super::*;

    pub fn autostart_root() -> Result<PathBuf, String> {
        Ok(PathBuf::new())
    }

    pub fn apply(_enabled: bool, _exe: &Path, _root: &Path) -> Result<(), String> {
        Err("Launch on startup is not supported on this operating system".to_string())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    fn test_root(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("aetheris-autostart-{tag}-{}", std::process::id()))
    }

    #[test]
    fn linux_autostart_entry_is_created_and_removed() {
        let root = test_root("create");
        let _ = std::fs::remove_dir_all(&root);
        let exe = Path::new("/opt/Aetheris Launcher/aetheris-launcher");

        set_enabled_with(true, exe, root.clone()).unwrap();
        let entry = root.join("autostart").join("aetheris-launcher.desktop");
        let content = std::fs::read_to_string(&entry).unwrap();
        assert!(content.contains("Exec=\"/opt/Aetheris Launcher/aetheris-launcher\""));
        assert!(content.contains("X-GNOME-Autostart-enabled=true"));

        set_enabled_with(false, exe, root.clone()).unwrap();
        assert!(!entry.exists());
        // Disabling again is a harmless no-op.
        set_enabled_with(false, exe, root.clone()).unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn linux_exec_quotes_special_characters() {
        let root = test_root("quote");
        let _ = std::fs::remove_dir_all(&root);
        let exe = Path::new("/home/user/$apps/Aetheris\"Launcher\"/bin");
        set_enabled_with(true, exe, root.clone()).unwrap();
        let content =
            std::fs::read_to_string(root.join("autostart").join("aetheris-launcher.desktop"))
                .unwrap();
        assert!(content.contains("Exec=\"/home/user/\\$apps/Aetheris\\\"Launcher\\\"/bin\""));
        let _ = std::fs::remove_dir_all(&root);
    }
}
