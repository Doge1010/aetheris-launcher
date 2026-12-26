use std::collections::HashMap;
use std::path::PathBuf;

use regex::Regex;

use crate::error::{LauncherError, Result};
use crate::minecraft::manifest::{Rule, RuleAction};

/// Host and launch feature flags evaluated against Mojang JSON rules.
#[derive(Debug, Clone)]
pub struct RuleContext {
    pub os_name: String,
    pub os_arch: String,
    pub os_version: String,
    pub features: HashMap<String, bool>,
}

impl RuleContext {
    /// Captures the current runtime host OS/architecture and requested launch features.
    pub fn current(has_custom_resolution: bool, is_demo_user: bool) -> Self {
        let os_name = if cfg!(target_os = "windows") {
            "windows"
        } else if cfg!(target_os = "macos") {
            "osx"
        } else {
            "linux"
        }
        .to_string();

        let os_arch = match std::env::consts::ARCH {
            "x86" => "x86",
            "x86_64" => "x64",
            "aarch64" => "arm64",
            other => other,
        }
        .to_string();

        let mut features = HashMap::new();
        features.insert("has_custom_resolution".to_string(), has_custom_resolution);
        features.insert("is_demo_user".to_string(), is_demo_user);

        Self {
            os_name,
            os_arch,
            os_version: sysinfo::System::os_version().unwrap_or_default(),
            features,
        }
    }
}

/// Evaluates Mojang sequential `rules` arrays (empty/absent means allowed).
pub fn evaluate_rules(rules: Option<&[Rule]>, ctx: &RuleContext) -> bool {
    let Some(rules) = rules else {
        return true;
    };
    if rules.is_empty() {
        return true;
    }

    let mut allowed = false;
    for rule in rules {
        if rule_matches(rule, ctx) {
            allowed = rule.action == RuleAction::Allow;
        }
    }
    allowed
}

fn rule_matches(rule: &Rule, ctx: &RuleContext) -> bool {
    if let Some(os) = &rule.os {
        if let Some(name) = &os.name {
            if name != &ctx.os_name {
                return false;
            }
        }
        if let Some(arch) = &os.arch {
            if arch != &ctx.os_arch {
                return false;
            }
        }
        if let Some(ver_pattern) = &os.version {
            let Ok(re) = Regex::new(ver_pattern) else {
                return false;
            };
            if !re.is_match(&ctx.os_version) {
                return false;
            }
        }
    }

    if let Some(features) = &rule.features {
        for (key, required) in features {
            let actual = ctx.features.get(key).copied().unwrap_or(false);
            if actual != *required {
                return false;
            }
        }
    }

    true
}

/// Converts Maven coordinates (`group:artifact:version[:classifier][@ext]`) to a relative path.
pub fn maven_to_path(coords: &str) -> Result<PathBuf> {
    let (base_coords, ext) = match coords.split_once('@') {
        Some((left, right)) => (left, right),
        None => (coords, "jar"),
    };

    let parts: Vec<&str> = base_coords.split(':').collect();
    if parts.len() < 3 || parts.len() > 4 {
        return Err(LauncherError::Validation(format!(
            "Invalid Maven coordinate: {coords}"
        )));
    }

    let group_path = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let filename = if parts.len() == 4 {
        format!("{artifact}-{version}-{}.{ext}", parts[3])
    } else {
        format!("{artifact}-{version}.{ext}")
    };

    Ok(PathBuf::from(group_path)
        .join(artifact)
        .join(version)
        .join(filename))
}

/// Resolves `${arch}` tokens inside Mojang `natives` classifier templates.
pub fn resolve_native_classifier(template: &str) -> String {
    let arch_bits = if cfg!(target_pointer_width = "64") {
        "64"
    } else {
        "32"
    };
    template.replace("${arch}", arch_bits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::minecraft::manifest::OsRule;

    #[test]
    fn converts_maven_coordinates_with_classifier_and_extension() {
        assert_eq!(
            maven_to_path("org.lwjgl:lwjgl:3.3.3").unwrap(),
            PathBuf::from("org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3.jar")
        );
        assert_eq!(
            maven_to_path("org.lwjgl:lwjgl:3.3.3:natives-linux").unwrap(),
            PathBuf::from("org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3-natives-linux.jar")
        );
        assert_eq!(
            maven_to_path("net.minecraftforge:forge:1.20.1:universal@zip").unwrap(),
            PathBuf::from("net/minecraftforge/forge/1.20.1/forge-1.20.1-universal.zip")
        );
    }

    #[test]
    fn evaluates_sequential_os_and_feature_rules() {
        let mut ctx = RuleContext::current(true, false);
        ctx.os_name = "linux".to_string();

        let rules = vec![
            Rule {
                action: RuleAction::Allow,
                os: None,
                features: None,
            },
            Rule {
                action: RuleAction::Disallow,
                os: Some(OsRule {
                    name: Some("osx".to_string()),
                    arch: None,
                    version: None,
                }),
                features: None,
            },
        ];
        assert!(evaluate_rules(Some(&rules), &ctx));

        ctx.os_name = "osx".to_string();
        assert!(!evaluate_rules(Some(&rules), &ctx));

        let custom_res_rule = vec![Rule {
            action: RuleAction::Allow,
            os: None,
            features: Some(HashMap::from([("has_custom_resolution".to_string(), true)])),
        }];
        assert!(evaluate_rules(Some(&custom_res_rule), &ctx));
    }
}
