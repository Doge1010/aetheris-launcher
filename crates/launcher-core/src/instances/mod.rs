use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use rusqlite::params;
use serde::{Deserialize, Serialize};
use tokio::fs;
use uuid::Uuid;
use zip::write::SimpleFileOptions;

use crate::database::Database;
use crate::error::{LauncherError, Result};
use crate::filesystem::AppPaths;
use crate::mods::ModSource;
use crate::settings::ModLoader;

/// Full persistent metadata for an isolated Minecraft instance.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceSummary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: Option<String>,
    pub mc_version: String,
    pub mod_loader: ModLoader,
    pub loader_version: Option<String>,
    pub game_dir: String,
    pub java_path: Option<String>,
    pub min_memory_mb: Option<u32>,
    pub max_memory_mb: Option<u32>,
    pub jvm_args: Option<String>,
    pub custom_width: Option<u32>,
    pub custom_height: Option<u32>,
    pub last_played_at: Option<String>,
    pub total_playtime_secs: i64,
    /// Source of the modpack this instance was installed from, if any.
    #[serde(default)]
    pub modpack_source: Option<ModSource>,
    #[serde(default)]
    pub modpack_project_id: Option<String>,
    #[serde(default)]
    pub modpack_version_id: Option<String>,
    #[serde(default)]
    pub modpack_version_number: Option<String>,
}

/// Identifies the modpack project and version an instance was installed from.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ModpackLink {
    pub source: ModSource,
    pub project_id: String,
    #[serde(default)]
    pub version_id: Option<String>,
    #[serde(default)]
    pub version_number: Option<String>,
}

const INSTANCE_COLUMNS: &str = "id, name, description, icon, mc_version, mod_loader, \
    loader_version, game_dir, java_path, min_memory_mb, max_memory_mb, jvm_args, \
    custom_width, custom_height, last_played_at, total_playtime_secs, modpack_source, \
    modpack_project_id, modpack_version_id, modpack_version_number";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateInstanceRequest {
    pub name: String,
    pub description: String,
    pub icon: Option<String>,
    pub mc_version: String,
    pub mod_loader: ModLoader,
    pub loader_version: Option<String>,
    pub java_path: Option<String>,
    pub min_memory_mb: Option<u32>,
    pub max_memory_mb: Option<u32>,
    pub jvm_args: Option<String>,
    pub custom_width: Option<u32>,
    pub custom_height: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInstanceRequest {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon: Option<String>,
    pub mc_version: String,
    pub mod_loader: ModLoader,
    pub loader_version: Option<String>,
    pub java_path: Option<String>,
    pub min_memory_mb: Option<u32>,
    pub max_memory_mb: Option<u32>,
    pub jvm_args: Option<String>,
    pub custom_width: Option<u32>,
    pub custom_height: Option<u32>,
}

const INSTANCE_SUBDIRS: &[&str] = &[
    "mods",
    "resourcepacks",
    "shaderpacks",
    "saves",
    "screenshots",
    "config",
    "logs",
];

/// Lists all saved instances ordered by most recently played, then creation time.
pub async fn list_instances(db: &Database) -> Result<Vec<InstanceSummary>> {
    db.with_conn(|conn| {
        let sql = format!(
            "SELECT {INSTANCE_COLUMNS} FROM instances \
             ORDER BY COALESCE(last_played_at, created_at) DESC"
        );
        let mut stmt = conn.prepare(&sql)?;

        let rows = stmt.query_map([], map_instance_row)?;
        let mut instances = Vec::new();
        for item in rows {
            instances.push(item?);
        }
        Ok(instances)
    })
    .await
}

pub async fn get_instance(db: &Database, id: &str) -> Result<InstanceSummary> {
    let id_owned = id.to_string();
    db.with_conn(move |conn| {
        let sql = format!("SELECT {INSTANCE_COLUMNS} FROM instances WHERE id = ?1");
        conn.query_row(&sql, params![id_owned], map_instance_row)
            .map_err(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => {
                    LauncherError::NotFound(format!("Instance {id_owned}"))
                }
                other => LauncherError::Database(other),
            })
    })
    .await
}

/// A single instance icon that was filled in after installation (for example a
/// modpack logo resolved later on startup). Returned to the UI so it can patch
/// its in-memory instance list without a full bootstrap round trip.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceIconUpdate {
    pub instance_id: String,
    pub icon: String,
}

/// Stores only the icon column for an instance, leaving every other field
/// (including the user's name and description) untouched.
pub async fn set_instance_icon(db: &Database, id: &str, icon: &str) -> Result<()> {
    let id = id.to_string();
    let icon = icon.trim().to_string();
    db.with_conn(move |conn| {
        let affected = conn.execute(
            "UPDATE instances SET icon = ?2 WHERE id = ?1",
            params![id, icon],
        )?;
        if affected == 0 {
            return Err(LauncherError::NotFound(format!("Instance {id}")));
        }
        Ok(())
    })
    .await
}

/// Creates a new isolated instance directory tree and persists it to SQLite.
pub async fn create_instance(
    db: &Database,
    paths: &AppPaths,
    req: CreateInstanceRequest,
) -> Result<InstanceSummary> {
    validate_instance_fields(
        &req.name,
        &req.mc_version,
        req.min_memory_mb,
        req.max_memory_mb,
    )?;

    let slug = slugify(&req.name);
    let short_id = &Uuid::new_v4().to_string()[..8];
    let id = format!("{slug}-{short_id}");
    let root_dir = paths.instance_dir(&id)?;
    let game_dir = root_dir.join(".minecraft");

    ensure_instance_tree(&game_dir).await?;

    let summary = InstanceSummary {
        id: id.clone(),
        name: req.name.trim().to_string(),
        description: req.description.trim().to_string(),
        icon: req.icon,
        mc_version: req.mc_version.trim().to_string(),
        mod_loader: req.mod_loader,
        loader_version: req.loader_version.filter(|s| !s.trim().is_empty()),
        game_dir: game_dir.to_string_lossy().into_owned(),
        java_path: req.java_path.filter(|s| !s.trim().is_empty()),
        min_memory_mb: req.min_memory_mb,
        max_memory_mb: req.max_memory_mb,
        jvm_args: req.jvm_args.filter(|s| !s.trim().is_empty()),
        custom_width: req.custom_width,
        custom_height: req.custom_height,
        last_played_at: None,
        total_playtime_secs: 0,
        modpack_source: None,
        modpack_project_id: None,
        modpack_version_id: None,
        modpack_version_number: None,
    };

    write_instance_manifest(&root_dir, &summary).await?;
    insert_instance_row(db, &summary).await?;
    Ok(summary)
}

/// Updates instance settings and keeps `instance.json` synchronized.
pub async fn update_instance(
    db: &Database,
    paths: &AppPaths,
    req: UpdateInstanceRequest,
) -> Result<InstanceSummary> {
    validate_instance_fields(
        &req.name,
        &req.mc_version,
        req.min_memory_mb,
        req.max_memory_mb,
    )?;
    let existing = get_instance(db, &req.id).await?;

    let updated = InstanceSummary {
        id: existing.id.clone(),
        name: req.name.trim().to_string(),
        description: req.description.trim().to_string(),
        icon: req.icon,
        mc_version: req.mc_version.trim().to_string(),
        mod_loader: req.mod_loader,
        loader_version: req.loader_version.filter(|s| !s.trim().is_empty()),
        game_dir: existing.game_dir.clone(),
        java_path: req.java_path.filter(|s| !s.trim().is_empty()),
        min_memory_mb: req.min_memory_mb,
        max_memory_mb: req.max_memory_mb,
        jvm_args: req.jvm_args.filter(|s| !s.trim().is_empty()),
        custom_width: req.custom_width,
        custom_height: req.custom_height,
        last_played_at: existing.last_played_at,
        total_playtime_secs: existing.total_playtime_secs,
        modpack_source: existing.modpack_source,
        modpack_project_id: existing.modpack_project_id,
        modpack_version_id: existing.modpack_version_id,
        modpack_version_number: existing.modpack_version_number,
    };

    let row = updated.clone();
    let loader_str = loader_to_str(row.mod_loader).to_string();
    db.with_conn(move |conn| {
        conn.execute(
            r#"
            UPDATE instances SET
                name = ?2, description = ?3, icon = ?4, mc_version = ?5,
                mod_loader = ?6, loader_version = ?7, java_path = ?8,
                min_memory_mb = ?9, max_memory_mb = ?10, jvm_args = ?11,
                custom_width = ?12, custom_height = ?13
            WHERE id = ?1
            "#,
            params![
                row.id,
                row.name,
                row.description,
                row.icon,
                row.mc_version,
                loader_str,
                row.loader_version,
                row.java_path,
                row.min_memory_mb,
                row.max_memory_mb,
                row.jvm_args,
                row.custom_width,
                row.custom_height,
            ],
        )?;
        Ok(())
    })
    .await?;

    let root_dir = paths.instance_dir(&updated.id)?;
    write_instance_manifest(&root_dir, &updated).await?;
    Ok(updated)
}

/// Duplicates an existing instance into a new isolated directory and DB record.
pub async fn duplicate_instance(
    db: &Database,
    paths: &AppPaths,
    source_id: &str,
    new_name: Option<String>,
) -> Result<InstanceSummary> {
    let source = get_instance(db, source_id).await?;
    let name = new_name
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| format!("{} (Copy)", source.name));

    let slug = slugify(&name);
    let short_id = &Uuid::new_v4().to_string()[..8];
    let new_id = format!("{slug}-{short_id}");

    let src_root = paths.instance_dir(&source.id)?;
    let dst_root = paths.instance_dir(&new_id)?;
    let dst_game_dir = dst_root.join(".minecraft");

    let src_game_dir = PathBuf::from(&source.game_dir);
    let dst_clone = dst_game_dir.clone();
    tokio::task::spawn_blocking(move || copy_dir_recursive(&src_game_dir, &dst_clone)).await??;
    let _ = src_root;

    let copy = InstanceSummary {
        id: new_id,
        name,
        game_dir: dst_game_dir.to_string_lossy().into_owned(),
        last_played_at: None,
        total_playtime_secs: 0,
        ..source
    };

    write_instance_manifest(&dst_root, &copy).await?;
    insert_instance_row(db, &copy).await?;
    Ok(copy)
}

/// Safely deletes an instance from SQLite and removes its isolated directory.
pub async fn delete_instance(db: &Database, paths: &AppPaths, id: &str) -> Result<()> {
    let existing = get_instance(db, id).await?;
    let root_dir = paths.instance_dir(&existing.id)?;
    let id_owned = existing.id;

    db.with_conn(move |conn| {
        conn.execute("DELETE FROM instances WHERE id = ?1", params![id_owned])?;
        Ok(())
    })
    .await?;

    if root_dir.exists() {
        fs::remove_dir_all(&root_dir).await?;
    }
    Ok(())
}

/// Exports an isolated instance (`instance.json` + `.minecraft/`) into a portable `.zip` archive.
pub async fn export_instance_zip(
    db: &Database,
    paths: &AppPaths,
    id: &str,
    dest_zip: &Path,
) -> Result<()> {
    let instance = get_instance(db, id).await?;
    let root_dir = paths.instance_dir(&instance.id)?;
    write_instance_manifest(&root_dir, &instance).await?;

    let dest_owned = dest_zip.to_path_buf();
    let root_clone = root_dir.clone();
    tokio::task::spawn_blocking(move || zip_directory(&root_clone, &dest_owned)).await?
}

/// Imports a portable instance `.zip` archive into a fresh isolated instance.
pub async fn import_instance_zip(
    db: &Database,
    paths: &AppPaths,
    src_zip: &Path,
    override_name: Option<String>,
) -> Result<InstanceSummary> {
    let zip_clone = src_zip.to_path_buf();
    let temp_id = format!("import-{}", &Uuid::new_v4().to_string()[..8]);
    let root_dir = paths.instance_dir(&temp_id)?;
    let root_clone = root_dir.clone();

    tokio::task::spawn_blocking(move || unzip_directory(&zip_clone, &root_clone)).await??;

    let manifest_bytes = fs::read(root_dir.join("instance.json")).await?;
    let mut parsed: InstanceSummary = serde_json::from_slice(&manifest_bytes)?;
    if let Some(name) = override_name.filter(|s| !s.trim().is_empty()) {
        parsed.name = name;
    }

    let final_id = format!(
        "{}-{}",
        slugify(&parsed.name),
        &Uuid::new_v4().to_string()[..8]
    );
    let final_root = paths.instance_dir(&final_id)?;
    fs::rename(&root_dir, &final_root).await?;

    let game_dir = final_root.join(".minecraft");
    ensure_instance_tree(&game_dir).await?;

    parsed.id = final_id;
    parsed.game_dir = game_dir.to_string_lossy().into_owned();
    parsed.last_played_at = None;
    parsed.total_playtime_secs = 0;

    write_instance_manifest(&final_root, &parsed).await?;
    insert_instance_row(db, &parsed).await?;
    Ok(parsed)
}

/// Updates `last_played_at` timestamp when an instance launches.
pub async fn mark_instance_played(db: &Database, id: &str) -> Result<()> {
    let id_owned = id.to_string();
    db.with_conn(move |conn| {
        conn.execute(
            "UPDATE instances SET last_played_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now') WHERE id = ?1",
            params![id_owned],
        )?;
        Ok(())
    })
    .await
}

pub async fn ensure_instance_tree(game_dir: &Path) -> Result<()> {
    fs::create_dir_all(game_dir).await?;
    for sub in INSTANCE_SUBDIRS {
        fs::create_dir_all(game_dir.join(sub)).await?;
    }
    Ok(())
}

async fn write_instance_manifest(root_dir: &Path, summary: &InstanceSummary) -> Result<()> {
    fs::create_dir_all(root_dir).await?;
    let bytes = serde_json::to_vec_pretty(summary)?;
    fs::write(root_dir.join("instance.json"), bytes).await?;
    Ok(())
}

async fn insert_instance_row(db: &Database, summary: &InstanceSummary) -> Result<()> {
    let row = summary.clone();
    let loader_str = loader_to_str(row.mod_loader).to_string();
    let modpack_source = row.modpack_source.map(mod_source_to_str);
    db.with_conn(move |conn| {
        conn.execute(
            r#"
            INSERT INTO instances (
                id, name, description, icon, mc_version, mod_loader, loader_version,
                game_dir, java_path, min_memory_mb, max_memory_mb, jvm_args,
                custom_width, custom_height, modpack_source, modpack_project_id,
                modpack_version_id, modpack_version_number
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                    ?15, ?16, ?17, ?18)
            "#,
            params![
                row.id,
                row.name,
                row.description,
                row.icon,
                row.mc_version,
                loader_str,
                row.loader_version,
                row.game_dir,
                row.java_path,
                row.min_memory_mb,
                row.max_memory_mb,
                row.jvm_args,
                row.custom_width,
                row.custom_height,
                modpack_source,
                row.modpack_project_id,
                row.modpack_version_id,
                row.modpack_version_number,
            ],
        )?;
        Ok(())
    })
    .await
}

/// Records the modpack project/version an instance belongs to and, when `target`
/// is supplied, retargets it to a different Minecraft/loader version.
/// Synchronizes `instance.json` and returns the updated summary.
pub async fn set_instance_modpack(
    db: &Database,
    paths: &AppPaths,
    id: &str,
    link: ModpackLink,
    target: Option<(String, ModLoader, Option<String>)>,
) -> Result<InstanceSummary> {
    let existing = get_instance(db, id).await?;
    let mut updated = InstanceSummary {
        modpack_source: Some(link.source),
        modpack_project_id: Some(link.project_id),
        modpack_version_id: link.version_id.filter(|s| !s.trim().is_empty()),
        modpack_version_number: link.version_number.filter(|s| !s.trim().is_empty()),
        ..existing
    };
    if let Some((mc_version, mod_loader, loader_version)) = target {
        if mc_version.trim().is_empty() {
            return Err(LauncherError::Validation(
                "Minecraft version cannot be empty".to_string(),
            ));
        }
        updated.mc_version = mc_version.trim().to_string();
        updated.mod_loader = mod_loader;
        updated.loader_version = loader_version.filter(|s| !s.trim().is_empty());
    }

    let row = updated.clone();
    let loader_str = loader_to_str(row.mod_loader).to_string();
    let source_str = row.modpack_source.map(mod_source_to_str);
    db.with_conn(move |conn| {
        conn.execute(
            r#"
            UPDATE instances SET
                mc_version = ?2, mod_loader = ?3, loader_version = ?4,
                modpack_source = ?5, modpack_project_id = ?6,
                modpack_version_id = ?7, modpack_version_number = ?8
            WHERE id = ?1
            "#,
            params![
                row.id,
                row.mc_version,
                loader_str,
                row.loader_version,
                source_str,
                row.modpack_project_id,
                row.modpack_version_id,
                row.modpack_version_number,
            ],
        )?;
        Ok(())
    })
    .await?;

    let root_dir = paths.instance_dir(&updated.id)?;
    write_instance_manifest(&root_dir, &updated).await?;
    Ok(updated)
}

fn map_instance_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<InstanceSummary> {
    let loader_str: String = row.get(5)?;
    let mod_loader = match loader_str.as_str() {
        "vanilla" => ModLoader::Vanilla,
        "fabric" => ModLoader::Fabric,
        "forge" => ModLoader::Forge,
        "neoforge" => ModLoader::NeoForge,
        "quilt" => ModLoader::Quilt,
        _ => ModLoader::Vanilla,
    };

    Ok(InstanceSummary {
        id: row.get(0)?,
        name: row.get(1)?,
        description: row.get(2)?,
        icon: row.get(3)?,
        mc_version: row.get(4)?,
        mod_loader,
        loader_version: row.get(6)?,
        game_dir: row.get(7)?,
        java_path: row.get(8)?,
        min_memory_mb: row.get(9)?,
        max_memory_mb: row.get(10)?,
        jvm_args: row.get(11)?,
        custom_width: row.get(12)?,
        custom_height: row.get(13)?,
        last_played_at: row.get(14)?,
        total_playtime_secs: row.get(15)?,
        modpack_source: row
            .get::<_, Option<String>>(16)?
            .and_then(|s| parse_mod_source(&s)),
        modpack_project_id: row.get(17)?,
        modpack_version_id: row.get(18)?,
        modpack_version_number: row.get(19)?,
    })
}

fn mod_source_to_str(source: ModSource) -> &'static str {
    match source {
        ModSource::Modrinth => "modrinth",
        ModSource::CurseForge => "curseforge",
    }
}

fn parse_mod_source(raw: &str) -> Option<ModSource> {
    match raw {
        "modrinth" => Some(ModSource::Modrinth),
        "curseforge" => Some(ModSource::CurseForge),
        _ => None,
    }
}

fn loader_to_str(loader: ModLoader) -> &'static str {
    match loader {
        ModLoader::Vanilla => "vanilla",
        ModLoader::Fabric => "fabric",
        ModLoader::Forge => "forge",
        ModLoader::NeoForge => "neoforge",
        ModLoader::Quilt => "quilt",
    }
}

fn validate_instance_fields(
    name: &str,
    mc_version: &str,
    min_mem: Option<u32>,
    max_mem: Option<u32>,
) -> Result<()> {
    if name.trim().is_empty() {
        return Err(LauncherError::Validation(
            "Instance name cannot be empty".to_string(),
        ));
    }
    if mc_version.trim().is_empty() {
        return Err(LauncherError::Validation(
            "Minecraft version cannot be empty".to_string(),
        ));
    }
    if let (Some(min), Some(max)) = (min_mem, max_mem) {
        if min > max {
            return Err(LauncherError::Validation(
                "Instance minimum memory cannot exceed maximum memory".to_string(),
            ));
        }
    }
    Ok(())
}

pub fn slugify(name: &str) -> String {
    let s: String = name
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let trimmed = s.trim_matches('-');
    if trimmed.is_empty() {
        "instance".to_string()
    } else {
        trimmed.chars().take(32).collect()
    }
}

pub fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    if !src.exists() {
        return Ok(());
    }
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let target = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn zip_directory(src_dir: &Path, dest_zip: &Path) -> Result<()> {
    let file = std::fs::File::create(dest_zip)?;
    let mut zip = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let mut stack = vec![src_dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            let rel = path
                .strip_prefix(src_dir)
                .map_err(|e| LauncherError::Validation(e.to_string()))?;
            let rel_str = rel.to_string_lossy().replace('\\', "/");

            if path.is_dir() {
                zip.add_directory(format!("{rel_str}/"), options)?;
                stack.push(path);
            } else {
                zip.start_file(rel_str, options)?;
                let mut f = std::fs::File::open(&path)?;
                let mut buf = Vec::new();
                f.read_to_end(&mut buf)?;
                zip.write_all(&buf)?;
            }
        }
    }

    zip.finish()?;
    Ok(())
}

fn unzip_directory(src_zip: &Path, dest_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dest_dir)?;
    let file = std::fs::File::open(src_zip)?;
    let mut archive = zip::ZipArchive::new(file)?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(enclosed) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out_path = dest_dir.join(enclosed);
        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf)?;
            std::fs::write(out_path, buf)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn creates_duplicates_exports_imports_and_deletes_isolated_instances() {
        let tmp = tempdir().unwrap();
        let paths = AppPaths::from_root(tmp.path());
        paths.ensure_dirs().await.unwrap();
        let db = Database::open(&paths.db_path).await.unwrap();

        let created = create_instance(
            &db,
            &paths,
            CreateInstanceRequest {
                name: "Survival Plus".into(),
                description: "Fabric survival".into(),
                icon: None,
                mc_version: "1.21.4".into(),
                mod_loader: ModLoader::Fabric,
                loader_version: Some("0.16.10".into()),
                java_path: None,
                min_memory_mb: Some(1024),
                max_memory_mb: Some(4096),
                jvm_args: None,
                custom_width: None,
                custom_height: None,
            },
        )
        .await
        .unwrap();

        assert!(Path::new(&created.game_dir).join("mods").is_dir());
        fs::write(Path::new(&created.game_dir).join("options.txt"), b"fov:90")
            .await
            .unwrap();

        let dup = duplicate_instance(&db, &paths, &created.id, Some("Survival Copy".into()))
            .await
            .unwrap();
        assert_ne!(dup.id, created.id);
        assert_eq!(
            fs::read(Path::new(&dup.game_dir).join("options.txt"))
                .await
                .unwrap(),
            b"fov:90"
        );

        let zip_path = tmp.path().join("export.zip");
        export_instance_zip(&db, &paths, &created.id, &zip_path)
            .await
            .unwrap();
        assert!(zip_path.is_file());

        let imported = import_instance_zip(&db, &paths, &zip_path, Some("Imported Pack".into()))
            .await
            .unwrap();
        assert_eq!(imported.name, "Imported Pack");
        assert_eq!(
            fs::read(Path::new(&imported.game_dir).join("options.txt"))
                .await
                .unwrap(),
            b"fov:90"
        );

        delete_instance(&db, &paths, &dup.id).await.unwrap();
        assert!(get_instance(&db, &dup.id).await.is_err());
        assert!(!paths.instance_dir(&dup.id).unwrap().exists());
    }
}
