use std::path::{Path, PathBuf};

use tokio::fs;

use crate::error::Result;
use crate::filesystem::AppPaths;
use crate::settings::ModLoader;

/// Compiled companion mod (see `client-mod/`): Minecraft 26.4.1, Fabric Loader >= 0.20.1,
/// Fabric API, Java 25. Embedded so released launchers ship the in-game Aetheris client
/// (HUD widgets, PvP / Survival modules and the in-game Right Shift settings menu) without
/// requiring a local JDK/Gradle toolchain. The mod owns its config
/// (`<game_dir>/config/aetheris-client.json`); all HUD settings are edited in game.
pub const BUNDLED_CLIENT_MOD_JAR: &[u8] = include_bytes!("../../resources/aetheris-client.jar");
/// Must match `mod_version` in `client-mod/gradle.properties`.
pub const CLIENT_MOD_VERSION: &str = "0.9.5";
/// Minecraft version the bundled JAR is built for (`fabric.mod.json` depends on `~26.4.1`).
pub const CLIENT_MOD_MC_VERSION: &str = "26.4.1";

/// `fabric.mod.json` declares `minecraft ~26.4.1`, i.e. 26.4.x with patch >= 1.
pub fn is_client_mod_mc_compatible(mc_version: &str) -> bool {
    let mut parts = mc_version.split('.');
    matches!(
        (parts.next(), parts.next(), parts.next(), parts.next()),
        (Some("26"), Some("4"), Some(patch), None)
            if patch.parse::<u32>().is_ok_and(|p| p >= 1)
    )
}

/// True when the instance's `mods/` folder contains an enabled Fabric API JAR
/// (the companion mod declares `fabric-api` as a hard dependency).
pub fn has_fabric_api(game_dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(game_dir.join("mods")) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        name.starts_with("fabric-api") && name.ends_with(".jar")
    })
}

/// Returns `None` when the bundled client mod may be injected into this instance, or a
/// short reason why it must be skipped (wrong loader, wrong Minecraft version, no Fabric API).
pub fn client_mod_incompatibility_reason(
    mc_version: &str,
    loader: ModLoader,
    game_dir: &Path,
) -> Option<String> {
    if !matches!(loader, ModLoader::Fabric | ModLoader::Quilt) {
        return Some(format!(
            "Needs Fabric or Quilt — this instance uses {loader:?}"
        ));
    }
    if !is_client_mod_mc_compatible(mc_version) {
        return Some(format!(
            "Built for Minecraft 26.4.x — this instance runs {mc_version}"
        ));
    }
    if !has_fabric_api(game_dir) {
        return Some("Fabric API was not found in this instance's mods folder".to_string());
    }
    None
}

/// Writes the embedded `aetheris-client.jar` to `<data_dir>/client-mod/` when missing or
/// stale, returning its path. Lets the launcher work without a local JDK/Gradle build.
pub async fn ensure_bundled_client_mod_jar(paths: &AppPaths) -> Result<PathBuf> {
    let dir = paths.data_dir.join("client-mod");
    fs::create_dir_all(&dir).await?;
    let path = dir.join("aetheris-client.jar");
    let needs_write = match fs::read(&path).await {
        Ok(existing) => existing != BUNDLED_CLIENT_MOD_JAR,
        Err(_) => true,
    };
    if needs_write {
        fs::write(&path, BUNDLED_CLIENT_MOD_JAR).await?;
    }
    Ok(path)
}

/// Copies the bundled `aetheris-client.jar` into or removes it from a Fabric instance's `mods/`.
pub async fn sync_client_mod_jar(paths: &AppPaths, game_dir: &Path, enable: bool) -> Result<bool> {
    let instance_jar = game_dir.join("mods").join("aetheris-client.jar");

    if !enable {
        if instance_jar.is_file() {
            fs::remove_file(&instance_jar).await?;
        }
        return Ok(false);
    }

    let bundled_jar = ensure_bundled_client_mod_jar(paths).await?;
    fs::create_dir_all(game_dir.join("mods")).await?;
    fs::copy(&bundled_jar, &instance_jar).await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn client_mod_compatibility_matches_fabric_dependency() {
        assert!(is_client_mod_mc_compatible("26.4.1"));
        assert!(is_client_mod_mc_compatible("26.4.3"));
        assert!(!is_client_mod_mc_compatible("26.4.0"));
        assert!(!is_client_mod_mc_compatible("26.5.0"));
        assert!(!is_client_mod_mc_compatible("1.21.1"));
        assert!(!is_client_mod_mc_compatible("26.4.1-pre1"));

        let tmp = tempdir().unwrap();
        let game_dir = tmp.path().join(".minecraft");
        // No mods folder yet -> Fabric API missing.
        assert!(
            client_mod_incompatibility_reason("26.4.1", ModLoader::Fabric, &game_dir).is_some()
        );
        assert!(
            client_mod_incompatibility_reason("26.4.1", ModLoader::Vanilla, &game_dir).is_some()
        );

        let mods = game_dir.join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::write(mods.join("fabric-api-0.170.1+26.4.1.jar"), b"jar").unwrap();
        assert!(
            client_mod_incompatibility_reason("26.4.1", ModLoader::Fabric, &game_dir).is_none()
        );
        assert!(client_mod_incompatibility_reason("26.4.1", ModLoader::Quilt, &game_dir).is_none());
        // Older Minecraft (e.g. the Cobblemon 1.21.1 instance) must be skipped, not injected.
        assert!(
            client_mod_incompatibility_reason("1.21.1", ModLoader::Fabric, &game_dir).is_some()
        );
    }

    #[tokio::test]
    async fn bundled_jar_is_embedded_and_extracted() {
        assert!(BUNDLED_CLIENT_MOD_JAR.len() > 10_000);
        // JAR magic bytes ("PK\x03\x04") prove a real zip archive was embedded.
        assert_eq!(&BUNDLED_CLIENT_MOD_JAR[..4], b"PK\x03\x04");

        let tmp = tempdir().unwrap();
        let paths = AppPaths::from_root(tmp.path());
        let path = ensure_bundled_client_mod_jar(&paths).await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), BUNDLED_CLIENT_MOD_JAR);

        // A stale file is overwritten with the embedded bytes.
        std::fs::write(&path, b"stale").unwrap();
        ensure_bundled_client_mod_jar(&paths).await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), BUNDLED_CLIENT_MOD_JAR);

        let game_dir = tmp.path().join(".minecraft");
        assert!(sync_client_mod_jar(&paths, &game_dir, true).await.unwrap());
        assert_eq!(
            std::fs::read(game_dir.join("mods").join("aetheris-client.jar")).unwrap(),
            BUNDLED_CLIENT_MOD_JAR
        );
        assert!(!sync_client_mod_jar(&paths, &game_dir, false).await.unwrap());
        assert!(!game_dir.join("mods").join("aetheris-client.jar").exists());
    }
}
