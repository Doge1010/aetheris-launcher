use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{LauncherError, Result};
use crate::minecraft::manifest::{ArgumentItem, ArgumentValue, VersionMetadata};
use crate::minecraft::prepare::PreparedMinecraft;
use crate::minecraft::rules::{evaluate_rules, RuleContext};
use crate::settings::AppSettings;

/// Parameters supplied when launching a Minecraft client process.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchOptions {
    pub version_id: String,
    pub player_name: String,
    pub player_uuid: String,
    pub access_token: String,
    pub user_type: String,
    pub game_dir: PathBuf,
    pub is_demo: bool,
    pub custom_resolution: Option<(u32, u32)>,
    #[serde(default)]
    pub server_address: Option<String>,
}

/// Complete JVM command specification ready for spawning.
#[derive(Debug, Clone)]
pub struct LaunchCommandSpec {
    pub java_executable: PathBuf,
    pub working_dir: PathBuf,
    pub args: Vec<String>,
}

/// Builds JVM + game arguments following official Mojang version rules.
pub fn build_launch_command(
    metadata: &VersionMetadata,
    prepared: &PreparedMinecraft,
    settings: &AppSettings,
    options: &LaunchOptions,
    java_executable: PathBuf,
) -> Result<LaunchCommandSpec> {
    let has_custom_res = options.custom_resolution.is_some();
    let ctx = RuleContext::current(has_custom_res, options.is_demo);

    let cp_sep = if cfg!(windows) { ";" } else { ":" };
    let classpath = prepared
        .classpath
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(cp_sep);

    let (res_w, res_h) = options.custom_resolution.unwrap_or((
        settings.minecraft.game_width,
        settings.minecraft.game_height,
    ));

    let mut vars = HashMap::new();
    vars.insert("auth_player_name", options.player_name.clone());
    vars.insert("version_name", metadata.id.clone());
    vars.insert(
        "game_directory",
        options.game_dir.to_string_lossy().into_owned(),
    );
    vars.insert(
        "assets_root",
        prepared.assets_dir.to_string_lossy().into_owned(),
    );
    vars.insert("assets_index_name", prepared.asset_index_id.clone());
    vars.insert("auth_uuid", options.player_uuid.clone());
    vars.insert("auth_access_token", options.access_token.clone());
    vars.insert("user_type", options.user_type.clone());
    vars.insert("version_type", metadata.version_type.clone());
    vars.insert(
        "natives_directory",
        prepared.natives_dir.to_string_lossy().into_owned(),
    );
    vars.insert("launcher_name", "Aetheris".to_string());
    vars.insert("launcher_version", env!("CARGO_PKG_VERSION").to_string());
    vars.insert("classpath", classpath);
    vars.insert("resolution_width", res_w.to_string());
    vars.insert("resolution_height", res_h.to_string());

    let mut args = Vec::new();
    args.push(format!("-Xms{}M", settings.minecraft.min_memory_mb));
    args.push(format!("-Xmx{}M", settings.minecraft.max_memory_mb));

    for extra in settings.minecraft.jvm_args.split_whitespace() {
        args.push(extra.to_string());
    }

    if let Some((arg_tpl, log_path)) = &prepared.logging_config {
        args.push(arg_tpl.replace("${path}", &log_path.to_string_lossy()));
    }

    if let Some(arguments) = &metadata.arguments {
        for item in &arguments.jvm {
            append_argument_item(item, &ctx, &vars, &mut args);
        }
        args.push(metadata.main_class.clone());
        for item in &arguments.game {
            append_argument_item(item, &ctx, &vars, &mut args);
        }
    } else if let Some(legacy) = &metadata.minecraft_arguments {
        args.push(format!(
            "-Djava.library.path={}",
            prepared.natives_dir.to_string_lossy()
        ));
        args.push("-cp".to_string());
        args.push(vars.get("classpath").cloned().unwrap_or_default());
        args.push(metadata.main_class.clone());
        for token in legacy.split_whitespace() {
            args.push(substitute_vars(token, &vars));
        }
    } else {
        return Err(LauncherError::Validation(format!(
            "Version {} has neither arguments nor minecraftArguments",
            metadata.id
        )));
    }

    if settings.minecraft.fullscreen {
        args.push("--fullscreen".to_string());
    }

    if let Some(addr) = options
        .server_address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if metadata.arguments.is_some() {
            args.push("--quickPlayMultiplayer".to_string());
            args.push(addr.to_string());
        } else {
            let (host, port) = crate::servers::parse_server_host_port(addr)?;
            args.push("--server".to_string());
            args.push(host);
            args.push("--port".to_string());
            args.push(port.to_string());
        }
    }

    Ok(LaunchCommandSpec {
        java_executable,
        working_dir: options.game_dir.clone(),
        args,
    })
}

fn append_argument_item(
    item: &ArgumentItem,
    ctx: &RuleContext,
    vars: &HashMap<&str, String>,
    out: &mut Vec<String>,
) {
    match item {
        ArgumentItem::Simple(raw) => out.push(substitute_vars(raw, vars)),
        ArgumentItem::Conditional { rules, value } => {
            if !evaluate_rules(Some(rules), ctx) {
                return;
            }
            match value {
                ArgumentValue::Single(v) => out.push(substitute_vars(v, vars)),
                ArgumentValue::Multiple(list) => {
                    for v in list {
                        out.push(substitute_vars(v, vars));
                    }
                }
            }
        }
    }
}

fn substitute_vars(template: &str, vars: &HashMap<&str, String>) -> String {
    let mut result = template.to_string();
    for (key, value) in vars {
        let needle = format!("${{{key}}}");
        if result.contains(&needle) {
            result = result.replace(&needle, value);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::minecraft::manifest::{
        AssetIndexRef, DownloadArtifact, VersionArguments, VersionDownloads,
    };

    #[test]
    fn builds_modern_launch_arguments_with_substitutions() {
        let metadata = VersionMetadata {
            id: "1.21.4".to_string(),
            version_type: "release".to_string(),
            main_class: "net.minecraft.client.main.Main".to_string(),
            assets: Some("19".to_string()),
            asset_index: AssetIndexRef {
                id: "19".to_string(),
                sha1: "abc".to_string(),
                size: 10,
                total_size: None,
                url: "https://example.com/19.json".to_string(),
            },
            downloads: VersionDownloads {
                client: DownloadArtifact {
                    sha1: "def".to_string(),
                    size: 20,
                    url: "https://example.com/client.jar".to_string(),
                    path: None,
                },
            },
            libraries: vec![],
            arguments: Some(VersionArguments {
                jvm: vec![
                    ArgumentItem::Simple("-Djava.library.path=${natives_directory}".into()),
                    ArgumentItem::Simple("-cp".into()),
                    ArgumentItem::Simple("${classpath}".into()),
                ],
                game: vec![
                    ArgumentItem::Simple("--username".into()),
                    ArgumentItem::Simple("${auth_player_name}".into()),
                    ArgumentItem::Simple("--version".into()),
                    ArgumentItem::Simple("${version_name}".into()),
                ],
            }),
            minecraft_arguments: None,
            java_version: None,
            logging: None,
        };

        let prepared = PreparedMinecraft {
            version_id: "1.21.4".into(),
            client_jar: PathBuf::from("/mc/versions/1.21.4/1.21.4.jar"),
            classpath: vec![
                PathBuf::from("/mc/libraries/a.jar"),
                PathBuf::from("/mc/versions/1.21.4/1.21.4.jar"),
            ],
            natives_dir: PathBuf::from("/mc/versions/1.21.4/natives"),
            assets_dir: PathBuf::from("/mc/assets"),
            asset_index_id: "19".into(),
            logging_config: None,
            required_java_major: 21,
        };

        let spec = build_launch_command(
            &metadata,
            &prepared,
            &AppSettings::default(),
            &LaunchOptions {
                version_id: "1.21.4".into(),
                player_name: "Steve".into(),
                player_uuid: "0000".into(),
                access_token: "tok".into(),
                user_type: "msa".into(),
                game_dir: PathBuf::from("/mc/instances/default"),
                is_demo: false,
                custom_resolution: None,
                server_address: None,
            },
            PathBuf::from("/usr/bin/java"),
        )
        .unwrap();

        assert!(spec.args.contains(&"-Xmx4096M".to_string()));
        assert!(spec
            .args
            .contains(&"net.minecraft.client.main.Main".to_string()));
        assert!(spec.args.contains(&"Steve".to_string()));
        assert!(spec
            .args
            .iter()
            .any(|a| a == "-Djava.library.path=/mc/versions/1.21.4/natives"));
    }
}
