use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha1::{Digest as _, Sha1};
use sha2::Sha512;
use tokio::fs;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::database::Database;
use crate::downloads::{Checksum, DownloadManager, DownloadProgress, DownloadTask};
use crate::error::{LauncherError, Result};
use crate::settings::ModLoader;

const MODRINTH_API: &str = "https://api.modrinth.com/v2";
const CURSEFORGE_API: &str = "https://api.curseforge.com/v1";
const CURSEFORGE_MC_GAME_ID: u32 = 432;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModSource {
    Modrinth,
    CurseForge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModSearchFilterSource {
    All,
    Modrinth,
    CurseForge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModSortBy {
    Relevance,
    Downloads,
    Updated,
}

/// Kinds of game content that can be browsed and installed into an instance.
///
/// String values match Modrinth's `project_type` values so the same value can
/// be sent to both the search API and the installer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ContentType {
    Mod,
    ResourcePack,
    Shader,
    DataPack,
}

impl ContentType {
    /// Human-readable name used in download progress labels.
    pub fn label(self) -> &'static str {
        match self {
            Self::Mod => "mod",
            Self::ResourcePack => "resource pack",
            Self::Shader => "shader pack",
            Self::DataPack => "data pack",
        }
    }

    /// Whether required dependencies (other projects) should be resolved and installed too.
    pub fn resolves_dependencies(self) -> bool {
        self == Self::Mod
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModSearchQuery {
    pub query: String,
    pub mc_version: Option<String>,
    pub loader: Option<ModLoader>,
    pub sort: ModSortBy,
    pub source: ModSearchFilterSource,
    pub project_type: String,
    pub offset: u32,
    pub limit: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModSearchResult {
    pub source: ModSource,
    pub id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub icon_url: Option<String>,
    pub downloads: u64,
    pub categories: Vec<String>,
    pub gallery_urls: Vec<String>,
    pub web_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModDependencyRef {
    pub project_id: String,
    pub version_id: Option<String>,
    pub dependency_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModVersionInfo {
    pub source: ModSource,
    pub project_id: String,
    pub version_id: String,
    pub name: String,
    pub version_number: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub download_url: Option<String>,
    pub filename: String,
    pub sha1: Option<String>,
    pub sha512: Option<String>,
    pub size: u64,
    pub dependencies: Vec<ModDependencyRef>,
    pub external_download_required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledModInfo {
    pub file_name: String,
    pub enabled: bool,
    pub mod_id: Option<String>,
    pub name: String,
    pub version: Option<String>,
    pub description: Option<String>,
    pub authors: Vec<String>,
    pub sha1: String,
    pub sha512: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModUpdateCandidate {
    pub file_name: String,
    pub current_sha512: String,
    pub project_id: String,
    pub latest_version: ModVersionInfo,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModInstallOutcome {
    pub installed_files: Vec<String>,
    pub resolved_dependencies: Vec<String>,
    pub warnings: Vec<String>,
    pub external_links: Vec<String>,
    /// Files that were already present in the destination folder (same content)
    /// and were therefore not downloaded or duplicated.
    #[serde(default)]
    pub already_installed: Vec<String>,
}

/// A piece of content recorded as installed into an instance through the launcher.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledContentEntry {
    pub source: ModSource,
    pub project_id: String,
    pub version_id: String,
    pub file_name: String,
}

// --- Modrinth API shapes ---

#[derive(Debug, Deserialize)]
struct MrSearchResponse {
    hits: Vec<MrSearchHit>,
}

#[derive(Debug, Deserialize)]
struct MrSearchHit {
    project_id: String,
    slug: String,
    title: String,
    description: String,
    author: String,
    icon_url: Option<String>,
    downloads: u64,
    categories: Vec<String>,
    #[serde(default)]
    gallery: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct MrVersion {
    id: String,
    project_id: String,
    name: String,
    version_number: String,
    game_versions: Vec<String>,
    loaders: Vec<String>,
    files: Vec<MrFile>,
    #[serde(default)]
    dependencies: Vec<MrDependency>,
}

#[derive(Debug, Deserialize)]
struct MrFile {
    url: String,
    filename: String,
    primary: bool,
    size: u64,
    hashes: MrHashes,
}

#[derive(Debug, Deserialize)]
struct MrHashes {
    sha1: Option<String>,
    sha512: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MrDependency {
    project_id: Option<String>,
    version_id: Option<String>,
    dependency_type: String,
}

// --- CurseForge API shapes ---

#[derive(Debug, Deserialize)]
struct CfSearchResponse {
    data: Vec<CfMod>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfMod {
    id: u64,
    slug: String,
    name: String,
    summary: String,
    download_count: u64,
    #[serde(default)]
    authors: Vec<CfAuthor>,
    logo: Option<CfLogo>,
    #[serde(default)]
    categories: Vec<CfCategory>,
    #[serde(default)]
    screenshots: Vec<CfLogo>,
    links: Option<CfLinks>,
}

#[derive(Debug, Deserialize)]
struct CfAuthor {
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfLogo {
    url: Option<String>,
    #[serde(default)]
    thumbnail_url: Option<String>,
}

impl CfLogo {
    /// Prefers the smaller thumbnail, falling back to the full-size logo.
    fn into_url(self) -> Option<String> {
        self.thumbnail_url.or(self.url)
    }
}

#[derive(Debug, Deserialize)]
struct CfModsResponse {
    data: Vec<CfMod>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfFingerprintResponse {
    data: CfFingerprintMatches,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfFingerprintMatches {
    #[serde(default)]
    exact_matches: Vec<CfExactMatch>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfExactMatch {
    #[serde(default)]
    id: Option<u64>,
    #[serde(default)]
    file: Option<CfFingerprintFile>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfFingerprintFile {
    #[serde(default)]
    mod_id: Option<u64>,
    #[serde(default)]
    file_name: Option<String>,
}

impl CfExactMatch {
    /// Mod id and file name of a fingerprint match, preferring the embedded file.
    fn mod_and_file(&self) -> Option<(u64, String)> {
        let file = self.file.as_ref()?;
        let file_name = file.file_name.clone()?;
        let mod_id = file.mod_id.or(self.id)?;
        Some((mod_id, file_name))
    }
}

#[derive(Debug, Deserialize)]
struct CfCategory {
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfLinks {
    website_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CfFilesResponse {
    data: Vec<CfFile>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfFile {
    id: u64,
    mod_id: u64,
    display_name: String,
    file_name: String,
    file_length: u64,
    download_url: Option<String>,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    hashes: Vec<CfHash>,
    #[serde(default)]
    dependencies: Vec<CfDep>,
}

#[derive(Debug, Deserialize)]
struct CfHash {
    value: String,
    algo: u8,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CfDep {
    mod_id: u64,
    relation_type: u8,
}

/// Searches Modrinth and optionally CurseForge (when an API key is supplied) with unified output.
pub async fn search_mods(
    downloader: &DownloadManager,
    query: &ModSearchQuery,
    curseforge_api_key: Option<&str>,
) -> Result<Vec<ModSearchResult>> {
    let mut combined = Vec::new();

    if matches!(
        query.source,
        ModSearchFilterSource::All | ModSearchFilterSource::Modrinth
    ) {
        let mr_results = search_modrinth(downloader, query).await?;
        combined.extend(mr_results);
    }

    if matches!(
        query.source,
        ModSearchFilterSource::All | ModSearchFilterSource::CurseForge
    ) {
        if let Some(api_key) = curseforge_api_key.filter(|k| !k.trim().is_empty()) {
            let cf_results = search_curseforge(downloader, query, api_key).await?;
            combined.extend(cf_results);
        } else if query.source == ModSearchFilterSource::CurseForge {
            return Err(LauncherError::Validation(
                "CurseForge API key is not configured. Add it in Settings or AETHERIS_CURSEFORGE_API_KEY."
                    .to_string(),
            ));
        }
    }

    if query.sort == ModSortBy::Downloads {
        combined.sort_by_key(|m| std::cmp::Reverse(m.downloads));
    }

    Ok(combined)
}

async fn search_modrinth(
    downloader: &DownloadManager,
    query: &ModSearchQuery,
) -> Result<Vec<ModSearchResult>> {
    let mut facets: Vec<Vec<String>> = vec![vec![format!("project_type:{}", query.project_type)]];
    if let Some(ver) = query.mc_version.as_deref().filter(|v| !v.is_empty()) {
        facets.push(vec![format!("versions:{ver}")]);
    }
    if let Some(loader) = query.loader {
        if loader != ModLoader::Vanilla && query.project_type == "mod" {
            facets.push(vec![format!("categories:{}", loader_slug(loader))]);
        }
    }

    let index = match query.sort {
        ModSortBy::Relevance => "relevance",
        ModSortBy::Downloads => "downloads",
        ModSortBy::Updated => "updated",
    };

    let facets_json = serde_json::to_string(&facets)?;
    let resp: MrSearchResponse = downloader
        .client()
        .get(format!("{MODRINTH_API}/search"))
        .query(&[
            ("query", query.query.as_str()),
            ("facets", facets_json.as_str()),
            ("index", index),
            ("offset", &query.offset.to_string()),
            ("limit", &query.limit.clamp(1, 50).to_string()),
        ])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let prefix = modrinth_web_prefix(&query.project_type);

    Ok(resp
        .hits
        .into_iter()
        .map(|h| ModSearchResult {
            source: ModSource::Modrinth,
            id: h.project_id,
            slug: h.slug.clone(),
            title: h.title,
            description: h.description,
            author: h.author,
            icon_url: h.icon_url,
            downloads: h.downloads,
            categories: h.categories,
            gallery_urls: h.gallery,
            web_url: format!("https://modrinth.com/{prefix}/{}", h.slug),
        })
        .collect())
}

async fn search_curseforge(
    downloader: &DownloadManager,
    query: &ModSearchQuery,
    api_key: &str,
) -> Result<Vec<ModSearchResult>> {
    let class_id = curseforge_class_id(&query.project_type).unwrap_or("6");
    let sort_field = match query.sort {
        ModSortBy::Relevance => "1",
        ModSortBy::Downloads => "6",
        ModSortBy::Updated => "3",
    };

    let mut params: Vec<(&str, String)> = vec![
        ("gameId", CURSEFORGE_MC_GAME_ID.to_string()),
        ("classId", class_id.to_string()),
        ("searchFilter", query.query.clone()),
        ("sortField", sort_field.to_string()),
        ("sortOrder", "desc".to_string()),
        ("index", query.offset.to_string()),
        ("pageSize", query.limit.clamp(1, 50).to_string()),
    ];

    if let Some(ver) = query.mc_version.as_deref().filter(|v| !v.is_empty()) {
        params.push(("gameVersion", ver.to_string()));
    }
    // Mod loaders only apply to mods; resource packs, shaders and data packs are loader-agnostic.
    if query.project_type == "mod" {
        if let Some(loader) = query.loader {
            if let Some(cf_type) = curseforge_modloader_type(loader) {
                params.push(("modLoaderType", cf_type.to_string()));
            }
        }
    }

    let resp: CfSearchResponse = downloader
        .client()
        .get(format!("{CURSEFORGE_API}/mods/search"))
        .header("x-api-key", api_key)
        .query(&params)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    Ok(resp
        .data
        .into_iter()
        .map(|m| ModSearchResult {
            source: ModSource::CurseForge,
            id: m.id.to_string(),
            slug: m.slug.clone(),
            title: m.name,
            description: m.summary,
            author: m
                .authors
                .first()
                .map(|a| a.name.clone())
                .unwrap_or_else(|| "Unknown".to_string()),
            icon_url: m.logo.and_then(CfLogo::into_url),
            downloads: m.download_count,
            categories: m.categories.into_iter().map(|c| c.name).collect(),
            gallery_urls: m.screenshots.into_iter().filter_map(|s| s.url).collect(),
            web_url: m.links.and_then(|l| l.website_url).unwrap_or_else(|| {
                format!(
                    "https://www.curseforge.com/minecraft/{}/{}",
                    curseforge_web_section(&query.project_type),
                    m.slug
                )
            }),
        })
        .collect())
}

/// Modrinth loader slug used to filter a project's versions for a content type.
///
/// Data-pack projects also publish Fabric/NeoForge wrapper mods as separate
/// versions, so only `datapack` versions may be offered for data packs.
/// Resource pack versions are tagged `minecraft`. Shader packs are left
/// unfiltered because their loaders (iris/optifine/canvas) are all valid.
fn modrinth_loader_filter(
    content_type: Option<ContentType>,
    loader: Option<ModLoader>,
) -> Option<&'static str> {
    match content_type {
        Some(ContentType::ResourcePack) => Some("minecraft"),
        Some(ContentType::DataPack) => Some("datapack"),
        Some(ContentType::Shader) => None,
        _ => loader.filter(|l| *l != ModLoader::Vanilla).map(loader_slug),
    }
}

/// Fetches compatible versions for a project on Modrinth or CurseForge.
///
/// Pass `content_type` so non-mod content is filtered with the right loader
/// (for example only `.zip` data-pack versions for data packs) and mod-loader
/// filters are never applied to it.
#[allow(clippy::too_many_arguments)]
pub async fn list_project_versions(
    downloader: &DownloadManager,
    source: ModSource,
    project_id: &str,
    mc_version: Option<&str>,
    loader: Option<ModLoader>,
    content_type: Option<ContentType>,
    curseforge_api_key: Option<&str>,
) -> Result<Vec<ModVersionInfo>> {
    match source {
        ModSource::Modrinth => {
            // Modrinth's route is singular: GET /v2/project/{id|slug}/version.
            let mut req = downloader
                .client()
                .get(format!("{MODRINTH_API}/project/{project_id}/version"));
            let mut query_params: Vec<(&str, String)> = Vec::new();
            if let Some(ver) = mc_version.filter(|v| !v.is_empty()) {
                query_params.push(("game_versions", serde_json::to_string(&[ver])?));
            }
            if let Some(slug) = modrinth_loader_filter(content_type, loader) {
                query_params.push(("loaders", serde_json::to_string(&[slug])?));
            }
            if !query_params.is_empty() {
                req = req.query(&query_params);
            }

            let versions: Vec<MrVersion> = req.send().await?.error_for_status()?.json().await?;
            Ok(versions.into_iter().filter_map(map_mr_version).collect())
        }
        ModSource::CurseForge => {
            let api_key = curseforge_api_key
                .filter(|k| !k.trim().is_empty())
                .ok_or_else(|| {
                    LauncherError::Validation(
                        "CurseForge API key required to query CurseForge files".to_string(),
                    )
                })?;

            let mut params: Vec<(&str, String)> = vec![("pageSize", "30".to_string())];
            if let Some(ver) = mc_version.filter(|v| !v.is_empty()) {
                params.push(("gameVersion", ver.to_string()));
            }
            if matches!(content_type, None | Some(ContentType::Mod)) {
                if let Some(l) = loader {
                    if let Some(cf_type) = curseforge_modloader_type(l) {
                        params.push(("modLoaderType", cf_type.to_string()));
                    }
                }
            }

            let resp: CfFilesResponse = downloader
                .client()
                .get(format!("{CURSEFORGE_API}/mods/{project_id}/files"))
                .header("x-api-key", api_key)
                .query(&params)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;

            Ok(resp.data.into_iter().map(map_cf_file).collect())
        }
    }
}

/// Resolves the folder a version should be installed into for a content type.
///
/// Data packs live inside a world save (`saves/<world>/datapacks`), so a world
/// folder name is required for them and must exist with a `level.dat`.
pub fn content_destination_dir(
    game_dir: &Path,
    content_type: ContentType,
    world: Option<&str>,
) -> Result<PathBuf> {
    match content_type {
        ContentType::Mod => Ok(game_dir.join("mods")),
        ContentType::ResourcePack => Ok(game_dir.join("resourcepacks")),
        ContentType::Shader => Ok(game_dir.join("shaderpacks")),
        ContentType::DataPack => {
            let world = world
                .map(str::trim)
                .filter(|w| !w.is_empty())
                .ok_or_else(|| {
                    LauncherError::Validation(
                        "Choose a world save to install this data pack into.".to_string(),
                    )
                })?;
            if world.starts_with('.') || world.contains(['/', '\\']) {
                return Err(LauncherError::Validation(format!(
                    "Invalid world folder name: {world}"
                )));
            }
            let world_dir = game_dir.join("saves").join(world);
            if !world_dir.join("level.dat").is_file() {
                return Err(LauncherError::Validation(format!(
                    "World \"{world}\" was not found in this instance's saves folder."
                )));
            }
            Ok(world_dir.join("datapacks"))
        }
    }
}

fn content_type_key(content_type: ContentType) -> &'static str {
    match content_type {
        ContentType::Mod => "mod",
        ContentType::ResourcePack => "resourcepack",
        ContentType::Shader => "shader",
        ContentType::DataPack => "datapack",
    }
}

fn source_key(source: ModSource) -> &'static str {
    match source {
        ModSource::Modrinth => "modrinth",
        ModSource::CurseForge => "curseforge",
    }
}

fn source_from_key(key: &str) -> Option<ModSource> {
    match key {
        "modrinth" => Some(ModSource::Modrinth),
        "curseforge" => Some(ModSource::CurseForge),
        _ => None,
    }
}

/// Plain file name check (no path separators, no hidden/relative names).
pub fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\'])
}

/// World key stored alongside tracked content: only data packs are world-scoped.
fn world_key(content_type: ContentType, world: Option<&str>) -> &str {
    if content_type == ContentType::DataPack {
        world.map(str::trim).unwrap_or("")
    } else {
        ""
    }
}

/// Returns the name of a file already in `dest_dir` whose contents match the
/// version (by size + SHA-1/SHA-512, or by file name when no hashes are known).
pub async fn find_existing_installed(dest_dir: &Path, version: &ModVersionInfo) -> Option<String> {
    if !dest_dir.is_dir() {
        return None;
    }
    let dir = dest_dir.to_path_buf();
    let item = version.clone();
    tokio::task::spawn_blocking(move || {
        let entries = std::fs::read_dir(&dir).ok()?;
        let sha1 = item.sha1.as_deref().map(str::to_ascii_lowercase);
        let sha512 = item.sha512.as_deref().map(str::to_ascii_lowercase);
        let has_hashes = sha1.is_some() || sha512.is_some();
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if !has_hashes {
                if name == item.filename {
                    return Some(name);
                }
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if item.size > 0 && meta.len() != item.size {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            let matches_sha1 = sha1
                .as_deref()
                .is_some_and(|h| hex::encode(Sha1::digest(&bytes)) == h);
            let matches_sha512 = !matches_sha1
                && sha512
                    .as_deref()
                    .is_some_and(|h| hex::encode(Sha512::digest(&bytes)) == h);
            if matches_sha1 || matches_sha512 {
                return Some(name);
            }
        }
        None
    })
    .await
    .ok()
    .flatten()
}

/// True when the tracked file exists in `dest_dir`. For mods, a disabled jar
/// (`<name>.jar.disabled`) counts as present too.
fn tracked_file_exists(dest_dir: &Path, content_type: ContentType, file_name: &str) -> bool {
    if !is_plain_file_name(file_name) {
        return false;
    }
    if dest_dir.join(file_name).is_file() {
        return true;
    }
    content_type == ContentType::Mod
        && !file_name.ends_with(".disabled")
        && dest_dir.join(format!("{file_name}.disabled")).is_file()
}

/// Lists content recorded as installed in this instance for a content type (and
/// world for data packs), dropping records whose file no longer exists on disk.
pub async fn list_installed_content(
    db: &Database,
    game_dir: &Path,
    instance_id: &str,
    content_type: ContentType,
    world: Option<&str>,
) -> Result<Vec<InstalledContentEntry>> {
    let dest_dir = match content_destination_dir(game_dir, content_type, world) {
        Ok(dir) => dir,
        Err(_) if content_type == ContentType::DataPack => return Ok(vec![]),
        Err(err) => return Err(err),
    };
    let instance_filter = instance_id.to_string();
    let type_key = content_type_key(content_type).to_string();
    let world_filter = world_key(content_type, world).to_string();

    let rows: Vec<(String, String, String, String)> = db
        .with_conn(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT project_source, project_id, version_id, file_name FROM installed_content \
                 WHERE instance_id = ?1 AND content_type = ?2 AND world = ?3",
            )?;
            let mapped = stmt
                .query_map(params![instance_filter, type_key, world_filter], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                })?;
            let mut out = Vec::new();
            for row in mapped {
                out.push(row?);
            }
            Ok(out)
        })
        .await?;

    let mut entries = Vec::new();
    let mut stale: Vec<(String, String)> = Vec::new();
    for (source, project_id, version_id, file_name) in rows {
        let on_disk = tracked_file_exists(&dest_dir, content_type, &file_name);
        match (source_from_key(&source), on_disk) {
            (Some(source), true) => entries.push(InstalledContentEntry {
                source,
                project_id,
                version_id,
                file_name,
            }),
            _ => stale.push((source, project_id)),
        }
    }

    if !stale.is_empty() {
        let instance_filter = instance_id.to_string();
        let type_key = content_type_key(content_type).to_string();
        let world_filter = world_key(content_type, world).to_string();
        db.with_conn(move |conn| {
            for (source, project_id) in &stale {
                conn.execute(
                    "DELETE FROM installed_content WHERE instance_id = ?1 AND content_type = ?2 \
                     AND world = ?3 AND project_source = ?4 AND project_id = ?5",
                    params![instance_filter, type_key, world_filter, source, project_id],
                )?;
            }
            Ok(())
        })
        .await?;
    }

    Ok(entries)
}

/// Records the installed file for a version (replacing any previous record for
/// the same project) and returns the previously recorded file name, if any.
async fn upsert_installed_content(
    db: &Database,
    instance_id: &str,
    content_type: ContentType,
    world: Option<&str>,
    version: &ModVersionInfo,
    file_name: &str,
) -> Result<Option<String>> {
    let instance_key = instance_id.to_string();
    let type_key = content_type_key(content_type).to_string();
    let world_key = world_key(content_type, world).to_string();
    let source_key = source_key(version.source).to_string();
    let project_id = version.project_id.clone();
    let version_id = version.version_id.clone();
    let file_name = file_name.to_string();

    db.with_conn(move |conn| {
        let previous: Option<String> = conn
            .query_row(
                "SELECT file_name FROM installed_content WHERE instance_id = ?1 AND content_type = ?2 \
                 AND world = ?3 AND project_source = ?4 AND project_id = ?5",
                params![instance_key, type_key, world_key, source_key, project_id],
                |row| row.get(0),
            )
            .optional()?;
        conn.execute(
            "INSERT INTO installed_content \
             (instance_id, content_type, world, project_source, project_id, version_id, file_name) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
             ON CONFLICT(instance_id, content_type, world, project_source, project_id) DO UPDATE SET \
             version_id = excluded.version_id, file_name = excluded.file_name, \
             installed_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')",
            params![
                instance_key,
                type_key,
                world_key,
                source_key,
                project_id,
                version_id,
                file_name
            ],
        )?;
        Ok(previous)
    })
    .await
}

/// Records a successfully installed primary version and removes the file from a
/// previous record for the same project when it was replaced by a different file
/// (so upgrading a mod/resource pack doesn't leave two versions behind).
pub async fn finalize_installed_content(
    db: &Database,
    game_dir: &Path,
    instance_id: &str,
    content_type: ContentType,
    world: Option<&str>,
    version: &ModVersionInfo,
) -> Result<()> {
    let world = (content_type == ContentType::DataPack)
        .then_some(world)
        .flatten();
    let dest_dir = content_destination_dir(game_dir, content_type, world)?;
    let Some(primary_file) = find_existing_installed(&dest_dir, version).await else {
        // Nothing was written to disk for the requested version (external-only download).
        return Ok(());
    };
    let previous =
        upsert_installed_content(db, instance_id, content_type, world, version, &primary_file)
            .await?;
    if let Some(previous) = previous {
        if previous != primary_file && is_plain_file_name(&previous) {
            let old_path = dest_dir.join(&previous);
            if old_path.is_file() {
                if let Err(err) = fs::remove_file(&old_path).await {
                    tracing::warn!(
                        path = %old_path.display(),
                        error = %err,
                        "Failed to remove replaced content file"
                    );
                }
            }
        }
    }
    Ok(())
}

/// Uninstalls content previously installed through the launcher: deletes its
/// file from the destination folder (a disabled mod jar, `<name>.disabled`, is
/// removed as well) and drops the tracking record. Returns the removed file
/// name, or `None` when this project has no tracking record in the instance.
pub async fn uninstall_installed_content(
    db: &Database,
    game_dir: &Path,
    instance_id: &str,
    content_type: ContentType,
    world: Option<&str>,
    source: ModSource,
    project_id: &str,
) -> Result<Option<String>> {
    let world = (content_type == ContentType::DataPack)
        .then_some(world)
        .flatten();
    let dest_dir = content_destination_dir(game_dir, content_type, world)?;

    let query_keys = (
        instance_id.to_string(),
        content_type_key(content_type).to_string(),
        world_key(content_type, world).to_string(),
        source_key(source).to_string(),
        project_id.to_string(),
    );
    let (instance_key, type_key, world_filter, source_key, project_key) = query_keys.clone();
    let existing: Option<String> = db
        .with_conn(move |conn| {
            let file_name = conn
                .query_row(
                    "SELECT file_name FROM installed_content WHERE instance_id = ?1 \
                     AND content_type = ?2 AND world = ?3 AND project_source = ?4 \
                     AND project_id = ?5",
                    params![
                        instance_key,
                        type_key,
                        world_filter,
                        source_key,
                        project_key
                    ],
                    |row| row.get(0),
                )
                .optional()?;
            Ok(file_name)
        })
        .await?;
    let Some(file_name) = existing else {
        return Ok(None);
    };
    if !is_plain_file_name(&file_name) {
        return Err(LauncherError::Validation(format!(
            "Invalid tracked file name: {file_name}"
        )));
    }

    // Remove the tracked file, tolerating a mod that was toggled off
    // (`<name>.disabled`) after it was installed.
    let mut removed = None;
    let direct = dest_dir.join(&file_name);
    if direct.is_file() {
        fs::remove_file(&direct).await?;
        removed = Some(file_name.clone());
    } else if content_type == ContentType::Mod && !file_name.ends_with(".disabled") {
        let disabled_name = format!("{file_name}.disabled");
        let disabled = dest_dir.join(&disabled_name);
        if disabled.is_file() {
            fs::remove_file(&disabled).await?;
            removed = Some(disabled_name);
        }
    }

    let (instance_key, type_key, world_filter, source_key, project_key) = query_keys;
    db.with_conn(move |conn| {
        conn.execute(
            "DELETE FROM installed_content WHERE instance_id = ?1 AND content_type = ?2 \
             AND world = ?3 AND project_source = ?4 AND project_id = ?5",
            params![
                instance_key,
                type_key,
                world_filter,
                source_key,
                project_key
            ],
        )?;
        Ok(())
    })
    .await?;

    Ok(removed.or(Some(file_name)))
}

/// Installs content into the folder for its type without dependency resolution.
#[allow(clippy::too_many_arguments)]
pub async fn install_content(
    downloader: &DownloadManager,
    game_dir: &Path,
    version: &ModVersionInfo,
    content_type: ContentType,
    world: Option<&str>,
    concurrency: usize,
    cancel: CancellationToken,
    progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
) -> Result<ModInstallOutcome> {
    install_content_inner(
        downloader,
        game_dir,
        version,
        content_type,
        world,
        None,
        concurrency,
        None,
        cancel,
        progress_tx,
    )
    .await
}

/// Installs a mod version and recursively resolves required dependencies into `game_dir/mods/`.
#[allow(clippy::too_many_arguments)]
pub async fn install_mod_with_dependencies(
    downloader: &DownloadManager,
    game_dir: &Path,
    version: &ModVersionInfo,
    mc_version: &str,
    loader: ModLoader,
    concurrency: usize,
    curseforge_api_key: Option<&str>,
    cancel: CancellationToken,
    progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
) -> Result<ModInstallOutcome> {
    install_content_inner(
        downloader,
        game_dir,
        version,
        ContentType::Mod,
        None,
        Some((mc_version, loader)),
        concurrency,
        curseforge_api_key,
        cancel,
        progress_tx,
    )
    .await
}

/// Installs content of any type. For mods, required dependencies are resolved
/// recursively against `mc_version`/`loader`; other content types are installed
/// as a single file because their dependencies are not mod-loader projects.
#[allow(clippy::too_many_arguments)]
async fn install_content_inner(
    downloader: &DownloadManager,
    game_dir: &Path,
    version: &ModVersionInfo,
    content_type: ContentType,
    world: Option<&str>,
    dependency_context: Option<(&str, ModLoader)>,
    concurrency: usize,
    curseforge_api_key: Option<&str>,
    cancel: CancellationToken,
    progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
) -> Result<ModInstallOutcome> {
    let content_dir = content_destination_dir(game_dir, content_type, world)?;
    fs::create_dir_all(&content_dir).await?;

    struct QueueItem {
        version: ModVersionInfo,
        /// True for required dependencies resolved while installing a mod.
        dependency: bool,
    }

    let mut queue = vec![QueueItem {
        version: version.clone(),
        dependency: false,
    }];
    let mut visited_projects = HashSet::new();
    visited_projects.insert(format!("{:?}:{}", version.source, version.project_id));

    let mut tasks = Vec::new();
    let mut installed_files = Vec::new();
    let mut resolved_dependencies = Vec::new();
    let mut warnings = Vec::new();
    let mut external_links = Vec::new();
    let mut already_installed = Vec::new();

    while let Some(QueueItem {
        version: item,
        dependency,
    }) = queue.pop()
    {
        if let Some(url) = &item.download_url {
            let file_name = Path::new(&item.filename)
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|name| *name == item.filename)
                .ok_or_else(|| {
                    LauncherError::Validation(format!(
                        "Invalid download filename: {}",
                        item.filename
                    ))
                })?;
            // Never install the same file twice: if identical content (same size
            // and hash) is already in the destination folder, reuse it instead.
            if let Some(existing) = find_existing_installed(&content_dir, &item).await {
                if !already_installed.contains(&existing) {
                    already_installed.push(existing);
                }
            } else {
                let dest = content_dir.join(file_name);
                let checksum = item.sha1.as_ref().map(|h| Checksum::Sha1(h.clone()));
                tasks.push(DownloadTask {
                    url: url.clone(),
                    destination: dest,
                    checksum,
                    expected_size: (item.size > 0).then_some(item.size),
                    label: item.filename.clone(),
                });
                installed_files.push(item.filename.clone());
                if dependency {
                    resolved_dependencies.push(item.filename.clone());
                }
            }
        } else {
            warnings.push(format!(
                "{} restricts third-party automated downloads; download manually.",
                item.filename
            ));
            external_links.push(item.project_id.clone());
        }

        let Some((mc_version, loader)) = dependency_context else {
            continue;
        };
        if !content_type.resolves_dependencies() {
            continue;
        }
        for dep in &item.dependencies {
            if dep.dependency_type == "incompatible" {
                warnings.push(format!(
                    "Dependency conflict reported with project {}",
                    dep.project_id
                ));
                continue;
            }
            if dep.dependency_type != "required" {
                continue;
            }

            let visit_key = format!("{:?}:{}", item.source, dep.project_id);
            if !visited_projects.insert(visit_key) {
                continue;
            }

            match list_project_versions(
                downloader,
                item.source,
                &dep.project_id,
                Some(mc_version),
                Some(loader),
                Some(ContentType::Mod),
                curseforge_api_key,
            )
            .await
            {
                Ok(mut candidates) => {
                    let chosen = dep
                        .version_id
                        .as_deref()
                        .and_then(|vid| candidates.iter().find(|c| c.version_id == vid).cloned())
                        .or_else(|| candidates.drain(..).next());

                    if let Some(dep_ver) = chosen {
                        queue.push(QueueItem {
                            version: dep_ver,
                            dependency: true,
                        });
                    } else {
                        warnings.push(format!(
                            "No compatible dependency version found for {} ({} {})",
                            dep.project_id,
                            mc_version,
                            loader_slug(loader)
                        ));
                    }
                }
                Err(err) => {
                    warnings.push(format!(
                        "Failed resolving dependency {}: {err}",
                        dep.project_id
                    ));
                }
            }
        }
    }

    let label = if content_type.resolves_dependencies() && resolved_dependencies.is_empty() {
        "Installing mods".to_string()
    } else if content_type.resolves_dependencies() {
        "Installing mods & dependencies".to_string()
    } else {
        format!("Installing {}", content_type.label())
    };
    downloader
        .download_batch(&label, tasks, concurrency, cancel, progress_tx)
        .await?;

    Ok(ModInstallOutcome {
        installed_files,
        resolved_dependencies,
        warnings,
        external_links,
        already_installed,
    })
}

/// Scans `game_dir/mods` for `.jar` and `.jar.disabled` mods and reads embedded metadata.
pub async fn list_installed_mods(game_dir: &Path) -> Result<Vec<InstalledModInfo>> {
    let mods_dir = game_dir.join("mods");
    if !mods_dir.is_dir() {
        return Ok(vec![]);
    }

    let mods_dir_clone = mods_dir.clone();
    tokio::task::spawn_blocking(move || {
        let mut results = Vec::new();
        for entry in std::fs::read_dir(&mods_dir_clone)? {
            let entry = entry?;
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let file_name = entry.file_name().to_string_lossy().into_owned();
            let enabled = if file_name.ends_with(".jar") {
                true
            } else if file_name.ends_with(".jar.disabled") {
                false
            } else {
                continue;
            };

            results.push(inspect_mod_jar(&path, file_name, enabled)?);
        }
        results.sort_by_key(|m| m.name.to_lowercase());
        Ok(results)
    })
    .await?
}

/// Toggles an installed mod between `.jar` and `.jar.disabled`.
pub async fn toggle_mod_enabled(game_dir: &Path, file_name: &str, enabled: bool) -> Result<String> {
    let mods_dir = game_dir.join("mods");
    let safe_name = Path::new(file_name)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| LauncherError::Validation("Invalid mod filename".to_string()))?;

    let src = mods_dir.join(safe_name);
    if !src.is_file() {
        return Err(LauncherError::NotFound(format!("Mod file {safe_name}")));
    }

    let next_name = if enabled {
        safe_name
            .strip_suffix(".disabled")
            .unwrap_or(safe_name)
            .to_string()
    } else if safe_name.ends_with(".disabled") {
        safe_name.to_string()
    } else {
        format!("{safe_name}.disabled")
    };

    if next_name != safe_name {
        fs::rename(src, mods_dir.join(&next_name)).await?;
    }
    Ok(next_name)
}

/// Deletes an installed mod file from `game_dir/mods`.
pub async fn remove_installed_mod(game_dir: &Path, file_name: &str) -> Result<()> {
    let safe_name = Path::new(file_name)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| LauncherError::Validation("Invalid mod filename".to_string()))?;
    let path = game_dir.join("mods").join(safe_name);
    if path.is_file() {
        fs::remove_file(path).await?;
    }
    Ok(())
}

/// Imports a local `.jar` file safely into `game_dir/mods/`.
pub async fn import_local_mod_file(game_dir: &Path, source_jar: &Path) -> Result<InstalledModInfo> {
    let ext = source_jar
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if ext != "jar" {
        return Err(LauncherError::Validation(
            "Only .jar files can be imported into mods/".to_string(),
        ));
    }

    let file_name = source_jar
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| LauncherError::Validation("Invalid JAR filename".to_string()))?
        .to_string();

    let mods_dir = game_dir.join("mods");
    fs::create_dir_all(&mods_dir).await?;
    let dest = mods_dir.join(&file_name);
    fs::copy(source_jar, &dest).await?;

    let dest_clone = dest.clone();
    tokio::task::spawn_blocking(move || inspect_mod_jar(&dest_clone, file_name, true)).await?
}

/// Queries Modrinth `POST /v2/version_files` with SHA-512 hashes to find newer mod versions.
pub async fn check_modrinth_updates(
    downloader: &DownloadManager,
    game_dir: &Path,
    mc_version: &str,
    loader: ModLoader,
) -> Result<Vec<ModUpdateCandidate>> {
    let installed = list_installed_mods(game_dir).await?;
    if installed.is_empty() {
        return Ok(vec![]);
    }

    let mut by_hash: HashMap<String, &InstalledModInfo> = HashMap::new();
    let mut hashes = Vec::new();
    for m in &installed {
        hashes.push(m.sha512.clone());
        by_hash.insert(m.sha512.clone(), m);
    }

    #[derive(Serialize)]
    struct UpdateBody<'a> {
        hashes: &'a [String],
        algorithm: &'static str,
        loaders: [&'static str; 1],
        game_versions: [&'a str; 1],
    }

    let resp = downloader
        .client()
        .post(format!("{MODRINTH_API}/version_files/update"))
        .json(&UpdateBody {
            hashes: &hashes,
            algorithm: "sha512",
            loaders: [loader_slug(loader)],
            game_versions: [mc_version],
        })
        .send()
        .await?
        .error_for_status()?;

    let map: HashMap<String, MrVersion> = resp.json().await?;
    let mut updates = Vec::new();
    for (old_hash, latest_mr) in map {
        if let Some(current) = by_hash.get(&old_hash) {
            if let Some(latest_ver) = map_mr_version(latest_mr) {
                if latest_ver.sha512.as_deref() != Some(old_hash.as_str()) {
                    updates.push(ModUpdateCandidate {
                        file_name: current.file_name.clone(),
                        current_sha512: old_hash,
                        project_id: latest_ver.project_id.clone(),
                        latest_version: latest_ver,
                    });
                }
            }
        }
    }

    Ok(updates)
}

/// Resolves project icon URLs for the mods installed in an instance, keyed by
/// mod JAR file name. Modrinth files are matched by the SHA-1 of their JAR;
/// CurseForge files are resolved from tracked install records and, when an API
/// key is configured, by fingerprint. Best-effort: a failing source is skipped
/// so icons from the other source are still returned.
pub async fn list_mod_icons(
    db: &Database,
    downloader: &DownloadManager,
    game_dir: &Path,
    instance_id: &str,
    curseforge_api_key: Option<&str>,
) -> Result<HashMap<String, String>> {
    let installed = list_installed_mods(game_dir).await?;
    if installed.is_empty() {
        return Ok(HashMap::new());
    }
    let mut icons = HashMap::new();

    match resolve_modrinth_icons(downloader, &installed).await {
        Ok(resolved) => icons.extend(resolved),
        Err(err) => tracing::warn!(error = %err, "Could not resolve Modrinth mod icons"),
    }

    if let Some(api_key) = curseforge_api_key.filter(|k| !k.trim().is_empty()) {
        let tracked = match tracked_curseforge_mods(db, instance_id).await {
            Ok(tracked) => tracked,
            Err(err) => {
                tracing::warn!(error = %err, "Could not read tracked CurseForge mods");
                Vec::new()
            }
        };
        match resolve_curseforge_icons(downloader, api_key, game_dir, &installed, &tracked, &icons)
            .await
        {
            Ok(resolved) => icons.extend(resolved),
            Err(err) => tracing::warn!(error = %err, "Could not resolve CurseForge mod icons"),
        }
    }

    Ok(icons)
}

/// Modrinth: `POST /version_files` (sha1 → version) then `GET /projects?ids=`.
async fn resolve_modrinth_icons(
    downloader: &DownloadManager,
    installed: &[InstalledModInfo],
) -> Result<HashMap<String, String>> {
    let hashes: Vec<String> = installed
        .iter()
        .map(|m| m.sha1.clone())
        .filter(|h| !h.is_empty())
        .collect();
    if hashes.is_empty() {
        return Ok(HashMap::new());
    }

    #[derive(Serialize)]
    struct HashBody<'a> {
        hashes: &'a [String],
        algorithm: &'static str,
    }

    let versions: HashMap<String, MrVersion> = downloader
        .client()
        .post(format!("{MODRINTH_API}/version_files"))
        .json(&HashBody {
            hashes: &hashes,
            algorithm: "sha1",
        })
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let mut project_ids: Vec<String> = versions
        .values()
        .map(|v| v.project_id.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    project_ids.dedup();
    if project_ids.is_empty() {
        return Ok(HashMap::new());
    }

    #[derive(Deserialize)]
    struct MrProjectIcon {
        id: String,
        icon_url: Option<String>,
    }

    let ids = serde_json::to_string(&project_ids)?;
    let projects: Vec<MrProjectIcon> = downloader
        .client()
        .get(format!("{MODRINTH_API}/projects"))
        .query(&[("ids", ids.as_str())])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;

    let icon_by_project: HashMap<String, String> = projects
        .into_iter()
        .filter_map(|p| p.icon_url.map(|url| (p.id, url)))
        .collect();

    Ok(installed
        .iter()
        .filter_map(|m| {
            let version = versions.get(&m.sha1)?;
            let url = icon_by_project.get(&version.project_id)?;
            Some((m.file_name.clone(), url.clone()))
        })
        .collect())
}

/// `(CurseForge mod id, file name)` for mods installed through the launcher.
async fn tracked_curseforge_mods(db: &Database, instance_id: &str) -> Result<Vec<(u64, String)>> {
    let instance_filter = instance_id.to_string();
    let rows: Vec<(String, String)> = db
        .with_conn(move |conn| {
            let mut stmt = conn.prepare(
                "SELECT project_id, file_name FROM installed_content \
                 WHERE instance_id = ?1 AND content_type = 'mod' AND project_source = 'curseforge'",
            )?;
            let mapped = stmt.query_map(params![instance_filter], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
            let mut out = Vec::new();
            for row in mapped {
                out.push(row?);
            }
            Ok(out)
        })
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(project_id, file_name)| {
            project_id
                .trim()
                .parse::<u64>()
                .ok()
                .map(|id| (id, file_name))
        })
        .collect())
}

async fn fetch_curseforge_mods(
    downloader: &DownloadManager,
    api_key: &str,
    mod_ids: &[u64],
) -> Result<Vec<CfMod>> {
    if mod_ids.is_empty() {
        return Ok(vec![]);
    }
    #[derive(Serialize)]
    struct Body<'a> {
        #[serde(rename = "modIds")]
        mod_ids: &'a [u64],
    }
    let resp: CfModsResponse = downloader
        .client()
        .post(format!("{CURSEFORGE_API}/mods"))
        .header("x-api-key", api_key)
        .json(&Body { mod_ids })
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(resp.data)
}

/// CurseForge: tracked installs by project id; other installed JARs by
/// Murmur2 fingerprint (`POST /fingerprints`), then logos via `POST /mods`.
async fn resolve_curseforge_icons(
    downloader: &DownloadManager,
    api_key: &str,
    game_dir: &Path,
    installed: &[InstalledModInfo],
    tracked: &[(u64, String)],
    known: &HashMap<String, String>,
) -> Result<HashMap<String, String>> {
    let mods_dir = game_dir.join("mods");
    let mut assignments: HashMap<u64, Vec<String>> = HashMap::new();
    for (mod_id, file_name) in tracked {
        if !known.contains_key(file_name) {
            assignments
                .entry(*mod_id)
                .or_default()
                .push(file_name.clone());
        }
    }

    // Untracked mods (modpack-managed or dropped in by hand): match by
    // CurseForge fingerprint and take the mod id from the returned file.
    let untracked: Vec<&InstalledModInfo> = installed
        .iter()
        .filter(|m| {
            !known.contains_key(&m.file_name)
                && !tracked.iter().any(|(_, file)| file == &m.file_name)
        })
        .collect();
    if !untracked.is_empty() {
        let mut fingerprints: Vec<u32> = Vec::new();
        for m in &untracked {
            let Ok(bytes) = fs::read(mods_dir.join(&m.file_name)).await else {
                continue;
            };
            fingerprints.push(curseforge_murmur2(&bytes));
        }
        fingerprints.sort_unstable();
        fingerprints.dedup();
        if !fingerprints.is_empty() {
            #[derive(Serialize)]
            struct FingerprintBody<'a> {
                fingerprints: &'a [u32],
            }
            let resp: CfFingerprintResponse = downloader
                .client()
                .post(format!("{CURSEFORGE_API}/fingerprints"))
                .header("x-api-key", api_key)
                .json(&FingerprintBody {
                    fingerprints: &fingerprints,
                })
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            for exact in &resp.data.exact_matches {
                let Some((mod_id, cf_file_name)) = exact.mod_and_file() else {
                    continue;
                };
                for ours in &untracked {
                    if ours.file_name.eq_ignore_ascii_case(&cf_file_name) {
                        assignments
                            .entry(mod_id)
                            .or_default()
                            .push(ours.file_name.clone());
                    }
                }
            }
        }
    }

    if assignments.is_empty() {
        return Ok(HashMap::new());
    }
    let ids: Vec<u64> = assignments.keys().copied().collect();
    let mods = fetch_curseforge_mods(downloader, api_key, &ids).await?;
    let mut out = HashMap::new();
    for m in mods {
        let Some(url) = m.logo.and_then(CfLogo::into_url) else {
            continue;
        };
        if let Some(files) = assignments.get(&m.id) {
            for file_name in files {
                if !known.contains_key(file_name) {
                    out.insert(file_name.clone(), url.clone());
                }
            }
        }
    }
    Ok(out)
}

/// Computes CurseForge's whitespace-stripped Murmur2 fingerprint for a local mod JAR.
pub fn curseforge_murmur2(bytes: &[u8]) -> u32 {
    let normalized: Vec<u8> = bytes
        .iter()
        .copied()
        .filter(|b| !matches!(b, 9 | 10 | 13 | 32))
        .collect();
    murmur2_hash(&normalized, 1)
}

fn murmur2_hash(data: &[u8], seed: u32) -> u32 {
    const M: u32 = 0x5bd1_e995;
    let mut h = seed ^ (data.len() as u32);
    let (chunks, rem) = data.as_chunks::<4>();

    for chunk in chunks {
        let mut k = u32::from_le_bytes(*chunk);
        k = k.wrapping_mul(M);
        k ^= k >> 24;
        k = k.wrapping_mul(M);
        h = h.wrapping_mul(M);
        h ^= k;
    }

    if rem.len() >= 3 {
        h ^= (rem[2] as u32) << 16;
    }
    if rem.len() >= 2 {
        h ^= (rem[1] as u32) << 8;
    }
    if !rem.is_empty() {
        h ^= rem[0] as u32;
        h = h.wrapping_mul(M);
    }

    h ^= h >> 13;
    h = h.wrapping_mul(M);
    h ^= h >> 15;
    h
}

fn inspect_mod_jar(path: &Path, file_name: String, enabled: bool) -> Result<InstalledModInfo> {
    let bytes = std::fs::read(path)?;
    let size_bytes = bytes.len() as u64;
    let sha1 = hex::encode(Sha1::digest(&bytes));
    let sha512 = hex::encode(Sha512::digest(&bytes));

    let mut info = InstalledModInfo {
        file_name: file_name.clone(),
        enabled,
        mod_id: None,
        name: file_name
            .trim_end_matches(".disabled")
            .trim_end_matches(".jar")
            .to_string(),
        version: None,
        description: None,
        authors: vec![],
        sha1,
        sha512,
        size_bytes,
    };

    let cursor = std::io::Cursor::new(&bytes);
    let Ok(mut archive) = zip::ZipArchive::new(cursor) else {
        return Ok(info);
    };

    if let Ok(mut f) = archive.by_name("fabric.mod.json") {
        let mut text = String::new();
        if f.read_to_string(&mut text).is_ok() {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                info.mod_id = v.get("id").and_then(|s| s.as_str()).map(str::to_string);
                if let Some(n) = v.get("name").and_then(|s| s.as_str()) {
                    info.name = n.to_string();
                }
                info.version = v
                    .get("version")
                    .and_then(|s| s.as_str())
                    .map(str::to_string);
                info.description = v
                    .get("description")
                    .and_then(|s| s.as_str())
                    .map(str::to_string);
                if let Some(arr) = v.get("authors").and_then(|a| a.as_array()) {
                    info.authors = arr
                        .iter()
                        .filter_map(|x| {
                            x.as_str().map(str::to_string).or_else(|| {
                                x.get("name").and_then(|n| n.as_str()).map(str::to_string)
                            })
                        })
                        .collect();
                }
                return Ok(info);
            }
        }
    }

    if let Ok(mut f) = archive.by_name("quilt.mod.json") {
        let mut text = String::new();
        if f.read_to_string(&mut text).is_ok() {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                let ql = v.get("quilt_loader");
                info.mod_id = ql
                    .and_then(|q| q.get("id"))
                    .and_then(|s| s.as_str())
                    .map(str::to_string);
                info.version = ql
                    .and_then(|q| q.get("version"))
                    .and_then(|s| s.as_str())
                    .map(str::to_string);
                if let Some(n) = ql
                    .and_then(|q| q.get("metadata"))
                    .and_then(|m| m.get("name"))
                    .and_then(|s| s.as_str())
                {
                    info.name = n.to_string();
                }
                return Ok(info);
            }
        }
    }

    for toml_path in ["META-INF/neoforge.mods.toml", "META-INF/mods.toml"] {
        if let Ok(mut f) = archive.by_name(toml_path) {
            let mut text = String::new();
            if f.read_to_string(&mut text).is_ok() {
                if let Ok(parsed) = toml::from_str::<toml::Value>(&text) {
                    if let Some(first) = parsed
                        .get("mods")
                        .and_then(|m| m.as_array())
                        .and_then(|a| a.first())
                    {
                        info.mod_id = first
                            .get("modId")
                            .and_then(|s| s.as_str())
                            .map(str::to_string);
                        if let Some(n) = first.get("displayName").and_then(|s| s.as_str()) {
                            info.name = n.to_string();
                        }
                        info.version = first
                            .get("version")
                            .and_then(|s| s.as_str())
                            .map(str::to_string);
                        info.description = first
                            .get("description")
                            .and_then(|s| s.as_str())
                            .map(str::to_string);
                        return Ok(info);
                    }
                }
            }
        }
    }

    Ok(info)
}

fn map_mr_version(v: MrVersion) -> Option<ModVersionInfo> {
    let primary = v
        .files
        .iter()
        .find(|f| f.primary)
        .or_else(|| v.files.first())?;

    Some(ModVersionInfo {
        source: ModSource::Modrinth,
        project_id: v.project_id,
        version_id: v.id,
        name: v.name,
        version_number: v.version_number,
        game_versions: v.game_versions,
        loaders: v.loaders,
        download_url: Some(primary.url.clone()),
        filename: primary.filename.clone(),
        sha1: primary.hashes.sha1.clone(),
        sha512: primary.hashes.sha512.clone(),
        size: primary.size,
        dependencies: v
            .dependencies
            .into_iter()
            .filter_map(|d| {
                d.project_id.map(|pid| ModDependencyRef {
                    project_id: pid,
                    version_id: d.version_id,
                    dependency_type: d.dependency_type,
                })
            })
            .collect(),
        external_download_required: false,
    })
}

fn map_cf_file(f: CfFile) -> ModVersionInfo {
    let sha1 = f
        .hashes
        .iter()
        .find(|h| h.algo == 1)
        .map(|h| h.value.clone());

    let mut loaders = BTreeSet::new();
    let mut mc_versions = Vec::new();
    for gv in f.game_versions {
        let lower = gv.to_ascii_lowercase();
        if matches!(lower.as_str(), "fabric" | "forge" | "neoforge" | "quilt") {
            loaders.insert(lower);
        } else {
            mc_versions.push(gv);
        }
    }

    let external_download_required = f.download_url.is_none();

    ModVersionInfo {
        source: ModSource::CurseForge,
        project_id: f.mod_id.to_string(),
        version_id: f.id.to_string(),
        name: f.display_name,
        version_number: f.file_name.clone(),
        game_versions: mc_versions,
        loaders: loaders.into_iter().collect(),
        download_url: f.download_url,
        filename: f.file_name,
        sha1,
        sha512: None,
        size: f.file_length,
        dependencies: f
            .dependencies
            .into_iter()
            .map(|d| ModDependencyRef {
                project_id: d.mod_id.to_string(),
                version_id: None,
                dependency_type: match d.relation_type {
                    3 => "required".to_string(),
                    2 => "optional".to_string(),
                    5 => "incompatible".to_string(),
                    _ => "embedded".to_string(),
                },
            })
            .collect(),
        external_download_required,
    }
}

fn modrinth_web_prefix(project_type: &str) -> &'static str {
    match project_type {
        "modpack" => "modpack",
        "resourcepack" => "resourcepack",
        "shader" => "shader",
        "datapack" => "datapack",
        _ => "mod",
    }
}

/// CurseForge class ids for the Minecraft content categories Aetheris browses.
fn curseforge_class_id(project_type: &str) -> Option<&'static str> {
    match project_type {
        "mod" => Some("6"),
        "modpack" => Some("4471"),
        "resourcepack" => Some("12"),
        "shader" => Some("6552"),
        "datapack" => Some("6945"),
        _ => None,
    }
}

/// CurseForge website section used as a fallback project URL when the API
/// response does not include one.
fn curseforge_web_section(project_type: &str) -> &'static str {
    match project_type {
        "modpack" => "modpacks",
        "resourcepack" => "texture-packs",
        "shader" => "shaders",
        "datapack" => "data-packs",
        _ => "mc-mods",
    }
}

pub fn loader_slug(loader: ModLoader) -> &'static str {
    match loader {
        ModLoader::Vanilla => "minecraft",
        ModLoader::Fabric => "fabric",
        ModLoader::Forge => "forge",
        ModLoader::NeoForge => "neoforge",
        ModLoader::Quilt => "quilt",
    }
}

fn curseforge_modloader_type(loader: ModLoader) -> Option<u8> {
    match loader {
        ModLoader::Vanilla => None,
        ModLoader::Forge => Some(1),
        ModLoader::Fabric => Some(4),
        ModLoader::Quilt => Some(5),
        ModLoader::NeoForge => Some(6),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::tempdir;
    use zip::write::SimpleFileOptions;

    #[test]
    fn computes_deterministic_curseforge_murmur2_ignoring_whitespace() {
        let a = curseforge_murmur2(b"hello world");
        let b = curseforge_murmur2(b"he llo\n\r\tworld");
        assert_eq!(a, b);
    }

    #[tokio::test]
    async fn inspects_toggles_and_removes_mod_jars() {
        let tmp = tempdir().unwrap();
        let game_dir = tmp.path().join(".minecraft");
        let mods_dir = game_dir.join("mods");
        fs::create_dir_all(&mods_dir).await.unwrap();

        let jar_path = mods_dir.join("example-1.0.0.jar");
        {
            let f = std::fs::File::create(&jar_path).unwrap();
            let mut zip = zip::ZipWriter::new(f);
            zip.start_file("fabric.mod.json", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(
                br#"{"schemaVersion":1,"id":"examplemod","version":"1.0.0","name":"Example Mod","authors":["Alice"]}"#,
            )
            .unwrap();
            zip.finish().unwrap();
        }

        let listed = list_installed_mods(&game_dir).await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].mod_id.as_deref(), Some("examplemod"));
        assert_eq!(listed[0].name, "Example Mod");
        assert!(listed[0].enabled);

        let disabled_name = toggle_mod_enabled(&game_dir, "example-1.0.0.jar", false)
            .await
            .unwrap();
        assert_eq!(disabled_name, "example-1.0.0.jar.disabled");
        let listed2 = list_installed_mods(&game_dir).await.unwrap();
        assert!(!listed2[0].enabled);

        remove_installed_mod(&game_dir, &disabled_name)
            .await
            .unwrap();
        assert!(list_installed_mods(&game_dir).await.unwrap().is_empty());
    }

    #[test]
    fn maps_content_types_to_source_categories() {
        assert_eq!(modrinth_web_prefix("mod"), "mod");
        assert_eq!(modrinth_web_prefix("resourcepack"), "resourcepack");
        assert_eq!(modrinth_web_prefix("shader"), "shader");
        assert_eq!(modrinth_web_prefix("datapack"), "datapack");
        assert_eq!(modrinth_web_prefix("modpack"), "modpack");
        assert_eq!(curseforge_class_id("mod"), Some("6"));
        assert_eq!(curseforge_class_id("resourcepack"), Some("12"));
        assert_eq!(curseforge_class_id("shader"), Some("6552"));
        assert_eq!(curseforge_class_id("datapack"), Some("6945"));
        assert_eq!(curseforge_class_id("unknown"), None);

        assert_eq!(
            modrinth_loader_filter(Some(ContentType::ResourcePack), Some(ModLoader::Fabric)),
            Some("minecraft")
        );
        assert_eq!(
            modrinth_loader_filter(Some(ContentType::DataPack), Some(ModLoader::Fabric)),
            Some("datapack")
        );
        assert_eq!(
            modrinth_loader_filter(Some(ContentType::Shader), Some(ModLoader::Fabric)),
            None
        );
        assert_eq!(
            modrinth_loader_filter(Some(ContentType::Mod), Some(ModLoader::Fabric)),
            Some("fabric")
        );
        assert_eq!(
            modrinth_loader_filter(Some(ContentType::Mod), Some(ModLoader::Vanilla)),
            None
        );
        // Unknown/legacy callers keep the original mod-style behaviour.
        assert_eq!(
            modrinth_loader_filter(None, Some(ModLoader::Forge)),
            Some("forge")
        );
    }

    #[test]
    fn content_destination_folders_and_world_validation() {
        let tmp = tempdir().unwrap();
        let game_dir = tmp.path().join(".minecraft");
        let world_dir = game_dir.join("saves").join("My World");
        std::fs::create_dir_all(&world_dir).unwrap();
        std::fs::write(world_dir.join("level.dat"), b"level").unwrap();

        assert_eq!(
            content_destination_dir(&game_dir, ContentType::Mod, None).unwrap(),
            game_dir.join("mods")
        );
        assert_eq!(
            content_destination_dir(&game_dir, ContentType::ResourcePack, None).unwrap(),
            game_dir.join("resourcepacks")
        );
        assert_eq!(
            content_destination_dir(&game_dir, ContentType::Shader, None).unwrap(),
            game_dir.join("shaderpacks")
        );
        assert_eq!(
            content_destination_dir(&game_dir, ContentType::DataPack, Some("My World")).unwrap(),
            world_dir.join("datapacks")
        );

        // Data packs need an existing world with a plain folder name.
        assert!(content_destination_dir(&game_dir, ContentType::DataPack, None).is_err());
        assert!(
            content_destination_dir(&game_dir, ContentType::DataPack, Some("Missing")).is_err()
        );
        assert!(
            content_destination_dir(&game_dir, ContentType::DataPack, Some("../My World")).is_err()
        );
        assert!(
            content_destination_dir(&game_dir, ContentType::DataPack, Some(".hidden")).is_err()
        );
    }

    #[tokio::test]
    async fn installs_non_mod_content_into_its_folder_without_dependencies() {
        let tmp = tempdir().unwrap();
        let game_dir = tmp.path().join(".minecraft");
        let world_dir = game_dir.join("saves").join("Survival");
        fs::create_dir_all(&world_dir).await.unwrap();
        fs::write(world_dir.join("level.dat"), b"level")
            .await
            .unwrap();

        let downloader = DownloadManager::new("aetheris-test/0.1").unwrap();
        // No download URL: nothing is fetched, but the outcome and destination
        // handling can still be exercised offline.
        let version = ModVersionInfo {
            source: ModSource::Modrinth,
            project_id: "pack".to_string(),
            version_id: "v1".to_string(),
            name: "Pack".to_string(),
            version_number: "1.0".to_string(),
            game_versions: vec!["1.20.1".to_string()],
            loaders: vec!["minecraft".to_string()],
            download_url: None,
            filename: "pack.zip".to_string(),
            sha1: None,
            sha512: None,
            size: 0,
            dependencies: vec![ModDependencyRef {
                project_id: "should-not-resolve".to_string(),
                version_id: None,
                dependency_type: "required".to_string(),
            }],
            external_download_required: true,
        };

        let outcome = install_content(
            &downloader,
            &game_dir,
            &version,
            ContentType::ResourcePack,
            None,
            4,
            CancellationToken::new(),
            None,
        )
        .await
        .unwrap();
        assert!(outcome.installed_files.is_empty());
        assert!(outcome.resolved_dependencies.is_empty());
        assert_eq!(outcome.external_links, vec!["pack".to_string()]);
        assert!(game_dir.join("resourcepacks").is_dir());

        let outcome = install_content(
            &downloader,
            &game_dir,
            &version,
            ContentType::DataPack,
            Some("Survival"),
            4,
            CancellationToken::new(),
            None,
        )
        .await
        .unwrap();
        assert!(outcome.resolved_dependencies.is_empty());
        assert!(world_dir.join("datapacks").is_dir());

        let err = install_content(
            &downloader,
            &game_dir,
            &version,
            ContentType::DataPack,
            None,
            4,
            CancellationToken::new(),
            None,
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("world save"));
    }

    fn test_version(
        project_id: &str,
        version_id: &str,
        filename: &str,
        bytes: &[u8],
    ) -> ModVersionInfo {
        ModVersionInfo {
            source: ModSource::Modrinth,
            project_id: project_id.to_string(),
            version_id: version_id.to_string(),
            name: version_id.to_string(),
            version_number: version_id.to_string(),
            game_versions: vec![],
            loaders: vec![],
            download_url: Some("https://example.invalid/file".to_string()),
            filename: filename.to_string(),
            sha1: Some(hex::encode(Sha1::digest(bytes))),
            sha512: Some(hex::encode(Sha512::digest(bytes))),
            size: bytes.len() as u64,
            dependencies: vec![],
            external_download_required: false,
        }
    }

    #[tokio::test]
    async fn detects_already_installed_content_and_never_duplicates_it() {
        let tmp = tempdir().unwrap();
        let game_dir = tmp.path().join(".minecraft");
        let shader_dir = game_dir.join("shaderpacks");
        fs::create_dir_all(&shader_dir).await.unwrap();
        let bytes = b"shader zip bytes";
        fs::write(shader_dir.join("cool-shader.zip"), bytes)
            .await
            .unwrap();
        let version = test_version("proj", "v1", "cool-shader.zip", bytes);
        assert_eq!(
            find_existing_installed(&shader_dir, &version)
                .await
                .as_deref(),
            Some("cool-shader.zip")
        );

        // Same file name but different contents is a different version, not a duplicate.
        let changed = test_version("proj", "v2", "cool-shader.zip", b"other shader bytes!");
        assert_eq!(find_existing_installed(&shader_dir, &changed).await, None);

        // Installing the identical file again reuses it instead of downloading/duplicating.
        let downloader = DownloadManager::new("aetheris-test/0.1").unwrap();
        let outcome = install_content(
            &downloader,
            &game_dir,
            &version,
            ContentType::Shader,
            None,
            4,
            CancellationToken::new(),
            None,
        )
        .await
        .unwrap();
        assert!(outcome.installed_files.is_empty());
        assert_eq!(
            outcome.already_installed,
            vec!["cool-shader.zip".to_string()]
        );
        assert_eq!(std::fs::read_dir(&shader_dir).unwrap().count(), 1);

        // Without hashes, fall back to a matching file name.
        let mut no_hash = test_version("proj", "v1", "cool-shader.zip", bytes);
        no_hash.sha1 = None;
        no_hash.sha512 = None;
        no_hash.size = 0;
        assert_eq!(
            find_existing_installed(&shader_dir, &no_hash)
                .await
                .as_deref(),
            Some("cool-shader.zip")
        );

        // A disabled mod jar (`.jar.disabled`) still counts as installed by hash.
        let mods_dir = game_dir.join("mods");
        fs::create_dir_all(&mods_dir).await.unwrap();
        let jar_bytes = b"mod jar bytes";
        fs::write(mods_dir.join("example-1.0.jar.disabled"), jar_bytes)
            .await
            .unwrap();
        let jar = test_version("modproj", "v1", "example-1.0.jar", jar_bytes);
        assert_eq!(
            find_existing_installed(&mods_dir, &jar).await.as_deref(),
            Some("example-1.0.jar.disabled")
        );
    }

    #[tokio::test]
    async fn tracks_installed_content_and_replaces_the_previous_file() {
        let tmp = tempdir().unwrap();
        let game_dir = tmp.path().join("game");
        let mods_dir = game_dir.join("mods");
        fs::create_dir_all(&mods_dir).await.unwrap();
        let db = Database::open(tmp.path().join("launcher.db"))
            .await
            .unwrap();
        let game_dir_str = game_dir.to_string_lossy().to_string();
        db.with_conn(move |conn| {
            conn.execute(
                "INSERT INTO instances (id, name, mc_version, mod_loader, game_dir) \
                 VALUES ('inst1', 'Test', '1.20.1', 'fabric', ?1)",
                params![game_dir_str],
            )?;
            Ok(())
        })
        .await
        .unwrap();

        // First install records the file.
        let old_bytes = b"old mod version bytes";
        fs::write(mods_dir.join("example-1.0.jar"), old_bytes)
            .await
            .unwrap();
        let old = test_version("proj1", "v1", "example-1.0.jar", old_bytes);
        finalize_installed_content(&db, &game_dir, "inst1", ContentType::Mod, None, &old)
            .await
            .unwrap();
        let listed = list_installed_content(&db, &game_dir, "inst1", ContentType::Mod, None)
            .await
            .unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].source, ModSource::Modrinth);
        assert_eq!(listed[0].project_id, "proj1");
        assert_eq!(listed[0].version_id, "v1");
        assert_eq!(listed[0].file_name, "example-1.0.jar");

        // Installing a newer version under a different file name replaces the old file.
        let new_bytes = b"new mod version bytes";
        fs::write(mods_dir.join("example-2.0.jar"), new_bytes)
            .await
            .unwrap();
        let new = test_version("proj1", "v2", "example-2.0.jar", new_bytes);
        finalize_installed_content(&db, &game_dir, "inst1", ContentType::Mod, None, &new)
            .await
            .unwrap();
        assert!(!mods_dir.join("example-1.0.jar").exists());
        assert!(mods_dir.join("example-2.0.jar").exists());
        let listed = list_installed_content(&db, &game_dir, "inst1", ContentType::Mod, None)
            .await
            .unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].version_id, "v2");
        assert_eq!(listed[0].file_name, "example-2.0.jar");

        // Records whose file is gone are dropped (and cleaned up).
        fs::remove_file(mods_dir.join("example-2.0.jar"))
            .await
            .unwrap();
        assert!(
            list_installed_content(&db, &game_dir, "inst1", ContentType::Mod, None)
                .await
                .unwrap()
                .is_empty()
        );

        // Data pack records are scoped to their world and ignore missing worlds.
        let world_dir = game_dir.join("saves").join("Survival");
        fs::create_dir_all(world_dir.join("datapacks"))
            .await
            .unwrap();
        fs::write(world_dir.join("level.dat"), b"level")
            .await
            .unwrap();
        let pack_bytes = b"data pack bytes";
        fs::write(world_dir.join("datapacks").join("pack.zip"), pack_bytes)
            .await
            .unwrap();
        let pack = test_version("packproj", "v1", "pack.zip", pack_bytes);
        finalize_installed_content(
            &db,
            &game_dir,
            "inst1",
            ContentType::DataPack,
            Some("Survival"),
            &pack,
        )
        .await
        .unwrap();
        let in_world = list_installed_content(
            &db,
            &game_dir,
            "inst1",
            ContentType::DataPack,
            Some("Survival"),
        )
        .await
        .unwrap();
        assert_eq!(in_world.len(), 1);
        assert_eq!(in_world[0].project_id, "packproj");
        let other_world = list_installed_content(
            &db,
            &game_dir,
            "inst1",
            ContentType::DataPack,
            Some("OtherWorld"),
        )
        .await
        .unwrap();
        assert!(other_world.is_empty());
    }

    #[tokio::test]
    async fn uninstalls_tracked_content_and_removes_its_file() {
        let tmp = tempdir().unwrap();
        let game_dir = tmp.path().join("game");
        let mods_dir = game_dir.join("mods");
        fs::create_dir_all(&mods_dir).await.unwrap();
        let db = Database::open(tmp.path().join("launcher.db"))
            .await
            .unwrap();
        let game_dir_str = game_dir.to_string_lossy().to_string();
        db.with_conn(move |conn| {
            conn.execute(
                "INSERT INTO instances (id, name, mc_version, mod_loader, game_dir) \
                 VALUES ('inst1', 'Test', '1.20.1', 'fabric', ?1)",
                params![game_dir_str],
            )?;
            Ok(())
        })
        .await
        .unwrap();

        let bytes = b"tracked mod bytes";
        fs::write(mods_dir.join("cool-1.0.jar"), bytes)
            .await
            .unwrap();
        let ver = test_version("proj-cool", "v1", "cool-1.0.jar", bytes);
        finalize_installed_content(&db, &game_dir, "inst1", ContentType::Mod, None, &ver)
            .await
            .unwrap();

        // A project with no tracking record is left alone.
        assert_eq!(
            uninstall_installed_content(
                &db,
                &game_dir,
                "inst1",
                ContentType::Mod,
                None,
                ModSource::Modrinth,
                "some-other-project"
            )
            .await
            .unwrap(),
            None
        );
        assert!(mods_dir.join("cool-1.0.jar").exists());

        // Disabling a mod renames the jar; uninstalling still removes it and
        // the record, and the record survives listing while disabled.
        fs::rename(
            mods_dir.join("cool-1.0.jar"),
            mods_dir.join("cool-1.0.jar.disabled"),
        )
        .await
        .unwrap();
        assert_eq!(
            list_installed_content(&db, &game_dir, "inst1", ContentType::Mod, None)
                .await
                .unwrap()
                .len(),
            1
        );
        let removed = uninstall_installed_content(
            &db,
            &game_dir,
            "inst1",
            ContentType::Mod,
            None,
            ModSource::Modrinth,
            "proj-cool",
        )
        .await
        .unwrap();
        assert_eq!(removed.as_deref(), Some("cool-1.0.jar.disabled"));
        assert!(!mods_dir.join("cool-1.0.jar.disabled").exists());
        assert!(
            list_installed_content(&db, &game_dir, "inst1", ContentType::Mod, None)
                .await
                .unwrap()
                .is_empty()
        );

        // Data packs are only uninstalled from the world they were installed into.
        let world_dir = game_dir.join("saves").join("Survival");
        fs::create_dir_all(world_dir.join("datapacks"))
            .await
            .unwrap();
        fs::write(world_dir.join("level.dat"), b"level")
            .await
            .unwrap();
        let other_world_dir = game_dir.join("saves").join("OtherWorld");
        fs::create_dir_all(other_world_dir.join("datapacks"))
            .await
            .unwrap();
        fs::write(other_world_dir.join("level.dat"), b"level")
            .await
            .unwrap();
        let pack_bytes = b"tracked pack bytes";
        fs::write(world_dir.join("datapacks").join("pack.zip"), pack_bytes)
            .await
            .unwrap();
        let pack = test_version("proj-pack", "v1", "pack.zip", pack_bytes);
        finalize_installed_content(
            &db,
            &game_dir,
            "inst1",
            ContentType::DataPack,
            Some("Survival"),
            &pack,
        )
        .await
        .unwrap();
        assert_eq!(
            uninstall_installed_content(
                &db,
                &game_dir,
                "inst1",
                ContentType::DataPack,
                Some("OtherWorld"),
                ModSource::Modrinth,
                "proj-pack"
            )
            .await
            .unwrap(),
            None
        );
        assert!(world_dir.join("datapacks").join("pack.zip").exists());
        let removed = uninstall_installed_content(
            &db,
            &game_dir,
            "inst1",
            ContentType::DataPack,
            Some("Survival"),
            ModSource::Modrinth,
            "proj-pack",
        )
        .await
        .unwrap();
        assert_eq!(removed.as_deref(), Some("pack.zip"));
        assert!(!world_dir.join("datapacks").join("pack.zip").exists());
        assert!(list_installed_content(
            &db,
            &game_dir,
            "inst1",
            ContentType::DataPack,
            Some("Survival")
        )
        .await
        .unwrap()
        .is_empty());
    }

    #[tokio::test]
    async fn tracks_curseforge_mods_for_icon_lookup_and_skips_network_without_mods() {
        let tmp = tempdir().unwrap();
        let game_dir = tmp.path().join("game");
        fs::create_dir_all(game_dir.join("mods")).await.unwrap();
        let db = Database::open(tmp.path().join("launcher.db"))
            .await
            .unwrap();
        let game_dir_str = game_dir.to_string_lossy().to_string();
        db.with_conn(move |conn| {
            conn.execute(
                "INSERT INTO instances (id, name, mc_version, mod_loader, game_dir) \
                 VALUES ('inst1', 'Test', '1.20.1', 'fabric', ?1)",
                params![game_dir_str],
            )?;
            Ok(())
        })
        .await
        .unwrap();

        // No mods on disk: nothing to resolve, so no network call is made.
        let downloader = DownloadManager::new("aetheris-test/0.1").unwrap();
        let empty = list_mod_icons(&db, &downloader, &game_dir, "inst1", Some("key"))
            .await
            .unwrap();
        assert!(empty.is_empty());

        // Tracked CurseForge mods are read from install records; non-numeric
        // and non-mod records are ignored.
        let cf_bytes = b"cf mod bytes";
        fs::write(game_dir.join("mods").join("cfmod-1.0.jar"), cf_bytes)
            .await
            .unwrap();
        let cf_version = test_version("123456", "v1", "cfmod-1.0.jar", cf_bytes);
        let mut cf_version = cf_version;
        cf_version.source = ModSource::CurseForge;
        finalize_installed_content(&db, &game_dir, "inst1", ContentType::Mod, None, &cf_version)
            .await
            .unwrap();
        let pack_bytes = b"pack";
        let world_dir = game_dir.join("saves").join("World");
        fs::create_dir_all(world_dir.join("datapacks"))
            .await
            .unwrap();
        fs::write(world_dir.join("level.dat"), b"level")
            .await
            .unwrap();
        fs::write(world_dir.join("datapacks").join("pack.zip"), pack_bytes)
            .await
            .unwrap();
        let mut dp = test_version("999", "v1", "pack.zip", pack_bytes);
        dp.source = ModSource::CurseForge;
        finalize_installed_content(
            &db,
            &game_dir,
            "inst1",
            ContentType::DataPack,
            Some("World"),
            &dp,
        )
        .await
        .unwrap();
        let tracked = tracked_curseforge_mods(&db, "inst1").await.unwrap();
        assert_eq!(tracked, vec![(123456, "cfmod-1.0.jar".to_string())]);

        // CurseForge logo selection prefers the thumbnail and the fingerprint
        // match prefers the embedded file's mod id.
        let logo: CfLogo = serde_json::from_str(
            r#"{"url":"https://cdn/full.png","thumbnailUrl":"https://cdn/thumb.png"}"#,
        )
        .unwrap();
        assert_eq!(logo.into_url().as_deref(), Some("https://cdn/thumb.png"));
        let logo: CfLogo = serde_json::from_str(r#"{"url":"https://cdn/full.png"}"#).unwrap();
        assert_eq!(logo.into_url().as_deref(), Some("https://cdn/full.png"));
        let exact: CfExactMatch =
            serde_json::from_str(r#"{"id":42,"file":{"modId":77,"fileName":"cfmod-1.0.jar"}}"#)
                .unwrap();
        assert_eq!(
            exact.mod_and_file(),
            Some((77, "cfmod-1.0.jar".to_string()))
        );
        let exact: CfExactMatch = serde_json::from_str(r#"{"id":42}"#).unwrap();
        assert_eq!(exact.mod_and_file(), None);
    }
}
