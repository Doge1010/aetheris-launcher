use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::database::Database;
use crate::error::{LauncherError, Result};

const SETTINGS_KEY: &str = "app_settings";

/// Supported UI theme modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

/// Supported Minecraft mod loaders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModLoader {
    Vanilla,
    #[default]
    Fabric,
    Forge,
    NeoForge,
    Quilt,
}

/// Visual theme and personalization preferences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeSettings {
    pub mode: ThemeMode,
    pub accent_color: String,
    pub custom_background_path: Option<String>,
    pub reduced_motion: bool,
}

impl Default for ThemeSettings {
    fn default() -> Self {
        Self {
            mode: ThemeMode::Dark,
            accent_color: "#3b82f6".to_string(),
            custom_background_path: None,
            reduced_motion: false,
        }
    }
}

/// General launcher behavior settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneralSettings {
    pub language: String,
    pub launch_on_startup: bool,
    pub close_to_tray: bool,
    pub sidebar_compact: bool,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            language: "en".to_string(),
            launch_on_startup: false,
            close_to_tray: false,
            sidebar_compact: false,
        }
    }
}

/// Global defaults applied to new or uncustomized Minecraft instances.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MinecraftDefaults {
    pub default_version: String,
    pub default_loader: ModLoader,
    pub default_instance_id: Option<String>,
    pub java_executable: Option<String>,
    pub auto_detect_java: bool,
    pub min_memory_mb: u32,
    pub max_memory_mb: u32,
    pub jvm_args: String,
    pub game_width: u32,
    pub game_height: u32,
    pub fullscreen: bool,
}

impl Default for MinecraftDefaults {
    fn default() -> Self {
        Self {
            default_version: "1.21.4".to_string(),
            default_loader: ModLoader::Fabric,
            default_instance_id: None,
            java_executable: None,
            auto_detect_java: true,
            min_memory_mb: 1024,
            max_memory_mb: 4096,
            jvm_args: "-XX:+UseG1GC -XX:+UnlockExperimentalVMOptions".to_string(),
            game_width: 1280,
            game_height: 720,
            fullscreen: false,
        }
    }
}

/// Network and download cache preferences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadSettings {
    pub download_location: Option<String>,
    pub max_concurrency: u16,
    pub bandwidth_limit_kbps: Option<u32>,
}

impl Default for DownloadSettings {
    fn default() -> Self {
        Self {
            download_location: None,
            max_concurrency: 8,
            bandwidth_limit_kbps: None,
        }
    }
}

/// Launcher resource and startup optimizations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PerformanceSettings {
    pub low_background_usage: bool,
    pub parallel_hash_verification: bool,
}

impl Default for PerformanceSettings {
    fn default() -> Self {
        Self {
            low_background_usage: true,
            parallel_hash_verification: true,
        }
    }
}

/// Optional third-party API configuration (never hardcoded in source).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct IntegrationSettings {
    pub microsoft_client_id: Option<String>,
    pub curseforge_api_key: Option<String>,
    /// GitHub `owner/repo` used by the launcher self-update check.
    pub update_repo: Option<String>,
}

/// Top-level persisted application configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub theme: ThemeSettings,
    pub general: GeneralSettings,
    pub minecraft: MinecraftDefaults,
    pub downloads: DownloadSettings,
    pub performance: PerformanceSettings,
    pub integrations: IntegrationSettings,
}

impl AppSettings {
    /// Validates setting invariants before saving to SQLite.
    pub fn validate(&self) -> Result<()> {
        if !is_valid_hex_color(&self.theme.accent_color) {
            return Err(LauncherError::Validation(format!(
                "Invalid accent hex color: {}",
                self.theme.accent_color
            )));
        }
        if self.minecraft.min_memory_mb < 256 {
            return Err(LauncherError::Validation(
                "Minimum memory allocation must be at least 256 MB".to_string(),
            ));
        }
        if self.minecraft.max_memory_mb < self.minecraft.min_memory_mb {
            return Err(LauncherError::Validation(
                "Maximum memory cannot be less than minimum memory".to_string(),
            ));
        }
        if self.minecraft.game_width < 320 || self.minecraft.game_height < 240 {
            return Err(LauncherError::Validation(
                "Game window resolution must be at least 320x240".to_string(),
            ));
        }
        if !(1..=32).contains(&self.downloads.max_concurrency) {
            return Err(LauncherError::Validation(
                "Download concurrency must be between 1 and 32".to_string(),
            ));
        }
        if let Some(location) = self
            .downloads
            .download_location
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let path = std::path::Path::new(location);
            if !path.is_absolute() {
                return Err(LauncherError::Validation(
                    "Custom download cache location must be an absolute path".to_string(),
                ));
            }
            if path.exists() && !path.is_dir() {
                return Err(LauncherError::Validation(
                    "Custom download cache location exists and is not a directory".to_string(),
                ));
            }
        }
        Ok(())
    }

    /// Loads persisted settings from SQLite, inserting defaults if absent.
    pub async fn load(db: &Database) -> Result<Self> {
        let raw: Option<String> = db
            .with_conn(|conn| {
                let value = conn
                    .query_row(
                        "SELECT value_json FROM settings WHERE key = ?1",
                        params![SETTINGS_KEY],
                        |row| row.get(0),
                    )
                    .optional()?;
                Ok(value)
            })
            .await?;

        match raw {
            Some(json) => Ok(serde_json::from_str(&json)?),
            None => {
                let defaults = Self::default();
                defaults.save(db).await?;
                Ok(defaults)
            }
        }
    }

    /// Validates and persists settings into SQLite.
    pub async fn save(&self, db: &Database) -> Result<()> {
        self.validate()?;
        let json = serde_json::to_string(self)?;
        db.with_conn(move |conn| {
            conn.execute(
                r#"
                INSERT INTO settings (key, value_json, updated_at)
                VALUES (?1, ?2, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
                ON CONFLICT(key) DO UPDATE SET
                    value_json = excluded.value_json,
                    updated_at = excluded.updated_at
                "#,
                params![SETTINGS_KEY, json],
            )?;
            Ok(())
        })
        .await
    }
}

fn is_valid_hex_color(value: &str) -> bool {
    let Some(hex) = value.strip_prefix('#') else {
        return false;
    };
    hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn loads_defaults_and_persists_updates() {
        let tmp = tempdir().unwrap();
        let db = Database::open(tmp.path().join("settings.db"))
            .await
            .unwrap();

        let mut settings = AppSettings::load(&db).await.unwrap();
        assert_eq!(settings.theme.mode, ThemeMode::Dark);
        assert_eq!(settings.theme.accent_color, "#3b82f6");

        settings.theme.accent_color = "#10b981".to_string();
        settings.minecraft.max_memory_mb = 6144;
        settings.save(&db).await.unwrap();

        let reloaded = AppSettings::load(&db).await.unwrap();
        assert_eq!(reloaded.theme.accent_color, "#10b981");
        assert_eq!(reloaded.minecraft.max_memory_mb, 6144);
    }

    #[test]
    fn rejects_invalid_memory_and_hex_color() {
        let mut settings = AppSettings::default();
        settings.theme.accent_color = "blue".to_string();
        assert!(settings.validate().is_err());

        settings = AppSettings::default();
        settings.minecraft.min_memory_mb = 4096;
        settings.minecraft.max_memory_mb = 2048;
        assert!(settings.validate().is_err());
    }
}
