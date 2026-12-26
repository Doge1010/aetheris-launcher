use std::collections::{BTreeSet, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};

use quick_xml::events::Event;
use quick_xml::Reader;
use serde::{Deserialize, Serialize};
use tokio::fs;
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::downloads::{
    verify_checksum, Checksum, DownloadManager, DownloadProgress, DownloadTask,
};
use crate::error::{LauncherError, Result};
use crate::filesystem::AppPaths;
use crate::minecraft::manifest::{Library, VersionArguments, VersionMetadata};
use crate::minecraft::prepare::PreparedMinecraft;
use crate::minecraft::rules::{evaluate_rules, maven_to_path, RuleContext};
use crate::settings::ModLoader;

/// Available loader version entry returned for a given Minecraft version.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderVersionEntry {
    pub version: String,
    pub stable: bool,
}

#[derive(Debug, Deserialize)]
struct FabricLoaderItem {
    loader: FabricLoaderMeta,
}

#[derive(Debug, Deserialize)]
struct FabricLoaderMeta {
    version: String,
    #[serde(default = "default_true")]
    stable: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LoaderProfilePatch {
    main_class: String,
    #[serde(default)]
    libraries: Vec<Library>,
    #[serde(default)]
    arguments: Option<VersionArguments>,
    #[serde(default)]
    minecraft_arguments: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ForgeInstallProfile {
    #[serde(default)]
    data: HashMap<String, ForgeDataSide>,
    #[serde(default)]
    processors: Vec<ForgeProcessor>,
    #[serde(default)]
    libraries: Vec<Library>,
    #[serde(default)]
    json: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ForgeDataSide {
    client: String,
}

#[derive(Debug, Deserialize)]
struct ForgeProcessor {
    #[serde(default)]
    sides: Vec<String>,
    jar: String,
    #[serde(default)]
    classpath: Vec<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    outputs: HashMap<String, String>,
}

/// Fetches available loader versions for `mc_version` from official Fabric/Quilt/Forge/NeoForge endpoints.
pub async fn list_loader_versions(
    downloader: &DownloadManager,
    mc_version: &str,
    loader: ModLoader,
) -> Result<Vec<LoaderVersionEntry>> {
    match loader {
        ModLoader::Vanilla => Ok(vec![]),
        ModLoader::Fabric => {
            let url = format!("https://meta.fabricmc.net/v2/versions/loader/{mc_version}");
            let items: Vec<FabricLoaderItem> = downloader
                .client()
                .get(&url)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            Ok(items
                .into_iter()
                .map(|i| LoaderVersionEntry {
                    version: i.loader.version,
                    stable: i.loader.stable,
                })
                .collect())
        }
        ModLoader::Quilt => {
            let url = format!("https://meta.quiltmc.org/v3/versions/loader/{mc_version}");
            let items: Vec<FabricLoaderItem> = downloader
                .client()
                .get(&url)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            Ok(items
                .into_iter()
                .map(|i| LoaderVersionEntry {
                    version: i.loader.version,
                    stable: i.loader.stable,
                })
                .collect())
        }
        ModLoader::Forge => {
            let xml = downloader
                .client()
                .get("https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml")
                .send()
                .await?
                .error_for_status()?
                .text()
                .await?;
            let prefix = format!("{mc_version}-");
            let mut versions: Vec<LoaderVersionEntry> = parse_maven_metadata_versions(&xml)
                .into_iter()
                .filter(|v| v.starts_with(&prefix))
                .map(|v| LoaderVersionEntry {
                    stable: !v.contains("beta") && !v.contains("alpha"),
                    version: v,
                })
                .collect();
            versions.reverse();
            Ok(versions)
        }
        ModLoader::NeoForge => {
            let xml = downloader
                .client()
                .get("https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml")
                .send()
                .await?
                .error_for_status()?
                .text()
                .await?;
            let nf_prefix = neoforge_version_prefix(mc_version);
            let mut versions: Vec<LoaderVersionEntry> = parse_maven_metadata_versions(&xml)
                .into_iter()
                .filter(|v| nf_prefix.as_ref().is_some_and(|p| v.starts_with(p)))
                .map(|v| LoaderVersionEntry {
                    stable: !v.contains("beta") && !v.contains("alpha"),
                    version: v,
                })
                .collect();
            versions.reverse();
            Ok(versions)
        }
    }
}

/// Installs the configured mod loader and merges its libraries, mainClass, and args over vanilla.
#[allow(clippy::too_many_arguments)]
pub async fn install_and_merge_loader(
    paths: &AppPaths,
    downloader: &DownloadManager,
    base_metadata: VersionMetadata,
    mut prepared: PreparedMinecraft,
    loader: ModLoader,
    loader_version: &str,
    java_executable: Option<&Path>,
    concurrency: usize,
    cancel: &CancellationToken,
    progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
) -> Result<(VersionMetadata, PreparedMinecraft)> {
    match loader {
        ModLoader::Vanilla => Ok((base_metadata, prepared)),
        ModLoader::Fabric | ModLoader::Quilt => {
            let url = if loader == ModLoader::Fabric {
                format!(
                    "https://meta.fabricmc.net/v2/versions/loader/{}/{loader_version}/profile/json",
                    base_metadata.id
                )
            } else {
                format!(
                    "https://meta.quiltmc.org/v3/versions/loader/{}/{loader_version}/profile/json",
                    base_metadata.id
                )
            };

            let patch: LoaderProfilePatch = downloader
                .client()
                .get(&url)
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;

            let mut merged = merge_profile_patch(base_metadata, patch);
            let extra_cp = download_extra_libraries(
                paths,
                downloader,
                &merged.libraries,
                concurrency,
                cancel,
                progress_tx,
            )
            .await?;
            merge_classpath(&mut prepared.classpath, extra_cp, &prepared.client_jar);
            merged.libraries.shrink_to_fit();
            Ok((merged, prepared))
        }
        ModLoader::Forge | ModLoader::NeoForge => {
            let java_bin = java_executable.ok_or_else(|| {
                LauncherError::NotFound(
                    "A compatible Java runtime is required to run Forge/NeoForge installer processors"
                        .to_string(),
                )
            })?;

            let installer_url = if loader == ModLoader::Forge {
                format!(
                    "https://maven.minecraftforge.net/net/minecraftforge/forge/{loader_version}/forge-{loader_version}-installer.jar"
                )
            } else {
                format!(
                    "https://maven.neoforged.net/releases/net/neoforged/neoforge/{loader_version}/neoforge-{loader_version}-installer.jar"
                )
            };

            let installer_path = paths
                .cache_dir
                .join("loaders")
                .join(format!("{loader_version}-installer.jar"));

            downloader
                .download_file(
                    &DownloadTask {
                        url: installer_url,
                        destination: installer_path.clone(),
                        checksum: None,
                        expected_size: None,
                        label: format!("{loader_version}-installer.jar"),
                    },
                    cancel,
                )
                .await?;

            let extract_dir = paths.cache_dir.join("loaders").join(loader_version);
            let inst_clone = installer_path.clone();
            let ext_clone = extract_dir.clone();
            let (install_profile, version_patch) = tokio::task::spawn_blocking(move || {
                unpack_forge_installer(&inst_clone, &ext_clone)
            })
            .await??;

            // Download both installer profile libraries and version.json libraries
            let mut all_libs = install_profile.libraries.clone();
            all_libs.extend(version_patch.libraries.clone());
            let extra_cp = download_extra_libraries(
                paths,
                downloader,
                &all_libs,
                concurrency,
                cancel,
                progress_tx,
            )
            .await?;

            run_forge_processors(
                paths,
                &installer_path,
                &extract_dir,
                &prepared.client_jar,
                &install_profile,
                java_bin,
                cancel,
            )
            .await?;

            let merged = merge_profile_patch(base_metadata, version_patch);
            merge_classpath(&mut prepared.classpath, extra_cp, &prepared.client_jar);
            Ok((merged, prepared))
        }
    }
}

pub(crate) fn merge_profile_patch(
    mut base: VersionMetadata,
    patch: LoaderProfilePatch,
) -> VersionMetadata {
    base.main_class = patch.main_class;

    let mut seen: BTreeSet<String> = base.libraries.iter().map(|l| l.name.clone()).collect();
    for lib in patch.libraries {
        if seen.insert(lib.name.clone()) {
            base.libraries.push(lib);
        }
    }

    if let Some(patch_args) = patch.arguments {
        match &mut base.arguments {
            Some(base_args) => {
                base_args.jvm.extend(patch_args.jvm);
                base_args.game.extend(patch_args.game);
            }
            None => base.arguments = Some(patch_args),
        }
    }

    if let Some(legacy) = patch.minecraft_arguments {
        base.minecraft_arguments = Some(legacy);
    }

    base
}

fn merge_classpath(classpath: &mut Vec<PathBuf>, extra: Vec<PathBuf>, client_jar: &Path) {
    let mut set: BTreeSet<PathBuf> = classpath.iter().cloned().collect();
    for p in extra {
        if set.insert(p.clone()) {
            classpath.push(p);
        }
    }
    // Keep client.jar at the end or intact in classpath
    if !set.contains(client_jar) {
        classpath.push(client_jar.to_path_buf());
    }
}

async fn download_extra_libraries(
    paths: &AppPaths,
    downloader: &DownloadManager,
    libraries: &[Library],
    concurrency: usize,
    cancel: &CancellationToken,
    progress_tx: Option<mpsc::UnboundedSender<DownloadProgress>>,
) -> Result<Vec<PathBuf>> {
    let ctx = RuleContext::current(false, false);
    let mut tasks = Vec::new();
    let mut cp = Vec::new();

    for lib in libraries {
        if !evaluate_rules(lib.rules.as_deref(), &ctx) {
            continue;
        }
        let rel_path = lib
            .downloads
            .as_ref()
            .and_then(|d| d.artifact.as_ref())
            .and_then(|a| a.path.as_deref())
            .map(PathBuf::from)
            .unwrap_or(maven_to_path(&lib.name)?);
        let dest = paths.libraries_dir.join(&rel_path);
        cp.push(dest.clone());

        if let Some(art) = lib.downloads.as_ref().and_then(|d| d.artifact.as_ref()) {
            if !art.url.is_empty() {
                tasks.push(DownloadTask {
                    url: art.url.clone(),
                    destination: dest,
                    checksum: Some(Checksum::Sha1(art.sha1.clone())),
                    expected_size: Some(art.size),
                    label: lib.name.clone(),
                });
            }
        } else {
            let base_url = lib
                .url
                .as_deref()
                .unwrap_or("https://libraries.minecraft.net");
            let url = format!(
                "{}/{}",
                base_url.trim_end_matches('/'),
                rel_path.to_string_lossy().replace('\\', "/")
            );
            tasks.push(DownloadTask {
                url,
                destination: dest,
                checksum: None,
                expected_size: None,
                label: lib.name.clone(),
            });
        }
    }

    downloader
        .download_batch(
            "Downloading mod loader libraries",
            tasks,
            concurrency,
            cancel.clone(),
            progress_tx,
        )
        .await?;

    Ok(cp)
}

fn unpack_forge_installer(
    installer_jar: &Path,
    extract_dir: &Path,
) -> Result<(ForgeInstallProfile, LoaderProfilePatch)> {
    if extract_dir.exists() {
        std::fs::remove_dir_all(extract_dir)?;
    }
    std::fs::create_dir_all(extract_dir)?;

    let file = std::fs::File::open(installer_jar)?;
    let mut archive = zip::ZipArchive::new(file)?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(enclosed) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out_path = extract_dir.join(&enclosed);
        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf)?;
            std::fs::write(&out_path, buf)?;
        }
    }

    let profile_bytes = std::fs::read(extract_dir.join("install_profile.json"))?;
    let profile: ForgeInstallProfile = serde_json::from_slice(&profile_bytes)?;

    let version_rel = profile
        .json
        .as_deref()
        .unwrap_or("version.json")
        .trim_start_matches('/');
    let version_bytes = std::fs::read(extract_dir.join(version_rel))?;
    let patch: LoaderProfilePatch = serde_json::from_slice(&version_bytes)?;

    Ok((profile, patch))
}

async fn run_forge_processors(
    paths: &AppPaths,
    installer_jar: &Path,
    extract_dir: &Path,
    minecraft_jar: &Path,
    profile: &ForgeInstallProfile,
    java_bin: &Path,
    cancel: &CancellationToken,
) -> Result<()> {
    let mut vars: HashMap<String, String> = HashMap::new();
    vars.insert(
        "MINECRAFT_JAR".to_string(),
        minecraft_jar.to_string_lossy().into_owned(),
    );
    vars.insert("SIDE".to_string(), "client".to_string());
    vars.insert(
        "ROOT".to_string(),
        paths.data_dir.to_string_lossy().into_owned(),
    );
    vars.insert(
        "INSTALLER".to_string(),
        installer_jar.to_string_lossy().into_owned(),
    );
    vars.insert(
        "LIBRARY_DIR".to_string(),
        paths.libraries_dir.to_string_lossy().into_owned(),
    );

    for (key, side_val) in &profile.data {
        let resolved = resolve_forge_token(&side_val.client, &paths.libraries_dir, extract_dir)?;
        vars.insert(key.clone(), resolved);
    }

    let cp_sep = if cfg!(windows) { ";" } else { ":" };

    for proc_item in &profile.processors {
        if cancel.is_cancelled() {
            return Err(LauncherError::Cancelled);
        }
        if !proc_item.sides.is_empty() && !proc_item.sides.iter().any(|s| s == "client") {
            continue;
        }

        // Skip processor if all declared outputs already exist with valid SHA-1
        if !proc_item.outputs.is_empty() {
            let mut all_valid = true;
            for (out_tpl, expected_sha1) in &proc_item.outputs {
                let out_path = PathBuf::from(substitute_braces(out_tpl, &vars));
                let clean_sha1 = expected_sha1.trim_matches('\'');
                if !out_path.is_file()
                    || verify_checksum(&out_path, &Checksum::Sha1(clean_sha1.to_string()))
                        .await
                        .is_err()
                {
                    all_valid = false;
                    break;
                }
            }
            if all_valid {
                continue;
            }
        }

        let jar_path = paths.libraries_dir.join(maven_to_path(&proc_item.jar)?);
        let main_class = read_jar_main_class(&jar_path)?;

        let mut cp_entries = vec![jar_path.to_string_lossy().into_owned()];
        for dep in &proc_item.classpath {
            cp_entries.push(
                paths
                    .libraries_dir
                    .join(maven_to_path(dep)?)
                    .to_string_lossy()
                    .into_owned(),
            );
        }

        let mut args = vec!["-cp".to_string(), cp_entries.join(cp_sep), main_class];
        for arg in &proc_item.args {
            let sub = substitute_braces(arg, &vars);
            args.push(resolve_forge_token(
                &sub,
                &paths.libraries_dir,
                extract_dir,
            )?);
        }

        let output = Command::new(java_bin).args(&args).output().await?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(LauncherError::Process(format!(
                "Forge processor {} failed: {}",
                proc_item.jar, stderr
            )));
        }
    }

    // Ensure extracted temp dir is preserved or cleaned up cleanly
    let _ = fs::metadata(extract_dir).await;
    Ok(())
}

fn resolve_forge_token(raw: &str, libraries_dir: &Path, extract_dir: &Path) -> Result<String> {
    if raw.starts_with('[') && raw.ends_with(']') {
        let inner = &raw[1..raw.len() - 1];
        return Ok(libraries_dir
            .join(maven_to_path(inner)?)
            .to_string_lossy()
            .into_owned());
    }
    if raw.starts_with('\'') && raw.ends_with('\'') && raw.len() >= 2 {
        return Ok(raw[1..raw.len() - 1].to_string());
    }
    if raw.starts_with('/') {
        let candidate = extract_dir.join(raw.trim_start_matches('/'));
        if candidate.exists() {
            return Ok(candidate.to_string_lossy().into_owned());
        }
    }
    Ok(raw.to_string())
}

fn substitute_braces(input: &str, vars: &HashMap<String, String>) -> String {
    let mut out = input.to_string();
    for (k, v) in vars {
        let needle = format!("{{{k}}}");
        if out.contains(&needle) {
            out = out.replace(&needle, v);
        }
    }
    out
}

fn read_jar_main_class(jar_path: &Path) -> Result<String> {
    let file = std::fs::File::open(jar_path)?;
    let mut archive = zip::ZipArchive::new(file)?;
    let mut manifest = archive.by_name("META-INF/MANIFEST.MF")?;
    let mut text = String::new();
    manifest.read_to_string(&mut text)?;

    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Main-Class:") {
            return Ok(rest.trim().to_string());
        }
    }
    Err(LauncherError::Validation(format!(
        "No Main-Class found in {}",
        jar_path.display()
    )))
}

/// Parses `<version>` tags out of a standard Maven `maven-metadata.xml` document.
pub fn parse_maven_metadata_versions(xml: &str) -> Vec<String> {
    let mut reader = Reader::from_str(xml);
    let mut in_version = false;
    let mut versions = Vec::new();
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) if e.name().as_ref() == b"version" => in_version = true,
            Ok(Event::End(e)) if e.name().as_ref() == b"version" => in_version = false,
            Ok(Event::Text(t)) if in_version => {
                if let Ok(text) = std::str::from_utf8(t.as_ref()) {
                    versions.push(text.trim().to_string());
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    versions
}

/// Maps Minecraft versions like `1.21.1` -> `21.1.` or `1.20.4` -> `20.4.` for NeoForge matching.
pub fn neoforge_version_prefix(mc_version: &str) -> Option<String> {
    let rest = mc_version.strip_prefix("1.")?;
    Some(format!("{rest}."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::minecraft::manifest::{
        ArgumentItem, AssetIndexRef, DownloadArtifact, VersionDownloads,
    };

    #[test]
    fn parses_maven_metadata_and_neoforge_prefixes() {
        let xml = r#"<metadata><versioning><versions>
            <version>1.20.1-47.2.0</version>
            <version>1.20.1-47.3.0</version>
        </versions></versioning></metadata>"#;
        let parsed = parse_maven_metadata_versions(xml);
        assert_eq!(parsed, vec!["1.20.1-47.2.0", "1.20.1-47.3.0"]);
        assert_eq!(neoforge_version_prefix("1.21.1").as_deref(), Some("21.1."));
    }

    #[test]
    fn merges_fabric_profile_patch_over_vanilla() {
        let base = VersionMetadata {
            id: "1.21.4".into(),
            version_type: "release".into(),
            main_class: "net.minecraft.client.main.Main".into(),
            assets: Some("19".into()),
            asset_index: AssetIndexRef {
                id: "19".into(),
                sha1: "a".into(),
                size: 1,
                total_size: None,
                url: "https://example.com/19.json".into(),
            },
            downloads: VersionDownloads {
                client: DownloadArtifact {
                    sha1: "b".into(),
                    size: 1,
                    url: "https://example.com/client.jar".into(),
                    path: None,
                },
            },
            libraries: vec![],
            arguments: Some(VersionArguments {
                jvm: vec![ArgumentItem::Simple("-cp".into())],
                game: vec![ArgumentItem::Simple("--username".into())],
            }),
            minecraft_arguments: None,
            java_version: None,
            logging: None,
        };

        let patch = LoaderProfilePatch {
            main_class: "net.fabricmc.loader.impl.launch.knot.KnotClient".into(),
            libraries: vec![Library {
                name: "net.fabricmc:fabric-loader:0.16.10".into(),
                downloads: None,
                natives: None,
                rules: None,
                extract: None,
                url: Some("https://maven.fabricmc.net/".into()),
            }],
            arguments: Some(VersionArguments {
                jvm: vec![ArgumentItem::Simple("-DFabricMcEmu=1".into())],
                game: vec![],
            }),
            minecraft_arguments: None,
        };

        let merged = merge_profile_patch(base, patch);
        assert_eq!(
            merged.main_class,
            "net.fabricmc.loader.impl.launch.knot.KnotClient"
        );
        assert_eq!(merged.libraries.len(), 1);
        assert_eq!(merged.arguments.unwrap().jvm.len(), 2);
    }
}
