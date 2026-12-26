use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use tokio::fs;

use crate::error::{LauncherError, Result};

/// OS-standard directory layout used across the launcher.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub config_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub instances_dir: PathBuf,
    pub assets_dir: PathBuf,
    pub libraries_dir: PathBuf,
    pub versions_dir: PathBuf,
    pub java_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub db_path: PathBuf,
}

/// Measured filesystem storage usage across managed directories.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageStats {
    pub data_dir: String,
    pub cache_dir: String,
    pub instances_bytes: u64,
    pub cache_bytes: u64,
    pub total_managed_bytes: u64,
}

/// Supported managed subdirectories inside an instance's `.minecraft` folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum InstanceFileCategory {
    Mods,
    ResourcePacks,
    ShaderPacks,
    Saves,
    Screenshots,
    Logs,
    Config,
}

impl InstanceFileCategory {
    pub fn folder_name(self) -> &'static str {
        match self {
            Self::Mods => "mods",
            Self::ResourcePacks => "resourcepacks",
            Self::ShaderPacks => "shaderpacks",
            Self::Saves => "saves",
            Self::Screenshots => "screenshots",
            Self::Logs => "logs",
            Self::Config => "config",
        }
    }
}

/// Entry returned when browsing an instance's managed folders.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceFileEntry {
    pub name: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub path: String,
}

/// Lists files and subdirectories inside an instance folder category.
pub async fn list_instance_files(
    game_dir: &Path,
    category: InstanceFileCategory,
) -> Result<Vec<InstanceFileEntry>> {
    let dir = game_dir.join(category.folder_name());
    if !dir.is_dir() {
        return Ok(vec![]);
    }

    let dir_clone = dir.clone();
    tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(&dir_clone)? {
            let entry = entry?;
            let meta = entry.metadata()?;
            out.push(InstanceFileEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                is_dir: meta.is_dir(),
                size_bytes: if meta.is_dir() {
                    dir_size(&entry.path())
                } else {
                    meta.len()
                },
                path: entry.path().to_string_lossy().into_owned(),
            });
        }
        out.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
        Ok(out)
    })
    .await?
}

/// Imports a file into an instance's managed folder (resource packs, shaders, mods, etc.).
pub async fn import_instance_file(
    game_dir: &Path,
    category: InstanceFileCategory,
    source_path: &Path,
) -> Result<InstanceFileEntry> {
    let name = source_path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| LauncherError::Validation("Invalid source file name".to_string()))?
        .to_string();
    let target_dir = game_dir.join(category.folder_name());
    fs::create_dir_all(&target_dir).await?;
    let dest = target_dir.join(&name);
    fs::copy(source_path, &dest).await?;
    let meta = fs::metadata(&dest).await?;
    Ok(InstanceFileEntry {
        name,
        is_dir: false,
        size_bytes: meta.len(),
        path: dest.to_string_lossy().into_owned(),
    })
}

/// Safely removes a single file or directory inside a category folder without traversal.
pub async fn delete_instance_file(
    game_dir: &Path,
    category: InstanceFileCategory,
    file_name: &str,
) -> Result<()> {
    let safe = Path::new(file_name)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| LauncherError::Validation("Invalid file name".to_string()))?;
    let target = game_dir.join(category.folder_name()).join(safe);
    if target.is_dir() {
        fs::remove_dir_all(target).await?;
    } else if target.is_file() {
        fs::remove_file(target).await?;
    }
    Ok(())
}

impl AppPaths {
    /// Discovers platform-native XDG/AppData/Application Support directories.
    pub fn discover() -> Result<Self> {
        let proj_dirs =
            ProjectDirs::from("dev", "aetheris", "aetheris-launcher").ok_or_else(|| {
                LauncherError::Validation(
                    "Unable to determine platform application directories".to_string(),
                )
            })?;

        Ok(Self::from_parts(
            proj_dirs.data_local_dir().to_path_buf(),
            proj_dirs.config_dir().to_path_buf(),
            proj_dirs.cache_dir().to_path_buf(),
        ))
    }

    /// Creates an isolated path layout rooted at `root` (useful for tests or portable mode).
    pub fn from_root(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref();
        Self::from_parts(root.join("data"), root.join("config"), root.join("cache"))
    }

    fn from_parts(data_dir: PathBuf, config_dir: PathBuf, cache_dir: PathBuf) -> Self {
        Self {
            instances_dir: data_dir.join("instances"),
            assets_dir: data_dir.join("assets"),
            libraries_dir: data_dir.join("libraries"),
            versions_dir: data_dir.join("versions"),
            java_dir: data_dir.join("java"),
            logs_dir: data_dir.join("logs"),
            db_path: data_dir.join("launcher.db"),
            data_dir,
            config_dir,
            cache_dir,
        }
    }

    /// Ensures all base launcher directories exist on disk.
    pub async fn ensure_dirs(&self) -> Result<()> {
        for dir in [
            &self.data_dir,
            &self.config_dir,
            &self.cache_dir,
            &self.instances_dir,
            &self.assets_dir,
            &self.libraries_dir,
            &self.versions_dir,
            &self.java_dir,
            &self.logs_dir,
        ] {
            fs::create_dir_all(dir).await?;
        }
        Ok(())
    }

    /// Returns the isolated root directory for a specific instance ID.
    pub fn instance_dir(&self, instance_id: &str) -> Result<PathBuf> {
        if instance_id.is_empty()
            || instance_id.contains('/')
            || instance_id.contains('\\')
            || instance_id.contains("..")
        {
            return Err(LauncherError::Validation(format!(
                "Invalid instance identifier: {instance_id}"
            )));
        }
        Ok(self.instances_dir.join(instance_id))
    }

    /// Computes actual byte usage for managed launcher directories.
    pub async fn storage_stats(&self) -> Result<StorageStats> {
        let instances_dir = self.instances_dir.clone();
        let cache_dir = self.cache_dir.clone();
        let data_dir = self.data_dir.clone();

        tokio::task::spawn_blocking(move || {
            let instances_bytes = dir_size(&instances_dir);
            let cache_bytes = dir_size(&cache_dir);
            let data_bytes = dir_size(&data_dir);

            StorageStats {
                data_dir: data_dir.to_string_lossy().into_owned(),
                cache_dir: cache_dir.to_string_lossy().into_owned(),
                instances_bytes,
                cache_bytes,
                total_managed_bytes: data_bytes.saturating_add(cache_bytes),
            }
        })
        .await
        .map_err(LauncherError::from)
    }
}

fn dir_size(path: &Path) -> u64 {
    if !path.exists() {
        return 0;
    }

    let mut total: u64 = 0;
    let mut stack = vec![path.to_path_buf()];

    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_file() {
                total = total.saturating_add(meta.len());
            } else if meta.is_dir() {
                stack.push(entry.path());
            }
        }
    }

    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn creates_and_measures_directories() {
        let tmp = tempdir().expect("tempdir");
        let paths = AppPaths::from_root(tmp.path());
        paths.ensure_dirs().await.expect("ensure_dirs");

        assert!(paths.instances_dir.is_dir());
        assert!(paths.assets_dir.is_dir());
        assert!(paths.libraries_dir.is_dir());
        assert!(paths.cache_dir.is_dir());

        let sample = paths.instances_dir.join("test.bin");
        tokio::fs::write(&sample, vec![1u8; 256]).await.unwrap();

        let stats = paths.storage_stats().await.unwrap();
        assert_eq!(stats.instances_bytes, 256);
        assert!(stats.total_managed_bytes >= 256);
    }

    #[test]
    fn rejects_path_traversal_instance_ids() {
        let paths = AppPaths::from_root("/tmp/aetheris-test");
        assert!(paths.instance_dir("../escape").is_err());
        assert!(paths.instance_dir("a/b").is_err());
        assert!(paths.instance_dir("").is_err());
        assert!(paths.instance_dir("vanilla-1.21.4").is_ok());
    }
}
