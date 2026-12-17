// Easter egg: user-defined codenames for Claude model families.
//
// `ccline codename` (undocumented on purpose) toggles the feature; the map
// lives in a small JSON file under the config dir and survives toggling off.
// When enabled, the model widget shows the codename instead of the display
// name: the current version of a family gets the family codename
// ("Opus 5.5" → "Clanker"), older ones their own ("Opus 4.8" → "Servitor")
// or, if unlisted, a number ("Opus 4.5" → "Clanker 4.5"). The Fable weekly-limit label follows the same map.

use serde_json::{Map, Value, json};
use std::env;
use std::fs;
use std::path::PathBuf;

use crate::util::home;

const DEFAULTS: [(&str, &str); 14] = [
    ("haiku", "Toaster"),
    ("haiku 4.5", "Kettle"),
    ("sonnet", "Scrappy"),
    ("sonnet 5", "Sprocket"),
    ("sonnet 4.6", "Junker"),
    ("opus", "Clanker"),
    ("opus 5", "Cogitator"),
    ("opus 4.8", "Servitor"),
    ("opus 4.7", "Rustbucket"),
    ("opus 4.6", "Tin Can"),
    ("fable", "Omnissiah"),
    ("fable 5.1", "Archmagos"),
    ("fable 5", "Magos"),
    ("mythos", "Basilisk"),
];

/// Current version per family; it renders as the bare codename, any other
/// version keeps its number. Bump when a new model generation ships.
const CURRENT: [(&str, &str); 5] = [
    ("haiku", "5.5"),
    ("sonnet", "5.5"),
    ("opus", "5.5"),
    ("fable", "5.2"),
    ("mythos", "5.2"),
];

/// The version token of a display name: "Claude Opus 4.8 (1M)" → "4.8".
fn version_of(name: &str) -> Option<&str> {
    name.split_whitespace()
        .find(|t| t.starts_with(|c: char| c.is_ascii_digit()))
        .map(|t| t.trim_end_matches(|c: char| !c.is_ascii_digit()))
}

fn config_path() -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .or_else(|| env::var_os("APPDATA")) // Windows
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"))
        .join("ccline")
        .join("codenames.json")
}

struct Config {
    enabled: bool,
    names: Map<String, Value>,
}

impl Config {
    fn defaults() -> Self {
        Self {
            enabled: false,
            names: DEFAULTS
                .iter()
                .map(|(k, v)| (k.to_string(), Value::String(v.to_string())))
                .collect(),
        }
    }

    /// The stored config; defaults (disabled) when the file is missing or
    /// unreadable.
    fn load() -> Self {
        let Some(v) = fs::read_to_string(config_path())
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        else {
            return Self::defaults();
        };
        let mut cfg = Self::defaults();
        cfg.enabled = v["enabled"].as_bool().unwrap_or(false);
        // Merge over defaults; null = unset.
        if let Some(m) = v["names"].as_object() {
            for (k, val) in m {
                cfg.names.insert(k.to_lowercase(), val.clone());
            }
        }
        cfg
    }

    fn save(&self) -> Result<(), String> {
        let path = config_path();
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let v = json!({ "enabled": self.enabled, "names": self.names });
        let mut text = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
        text.push('\n');
        fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Rewrites a model display name using the active map; identity when off.
pub(crate) fn apply(name: &str) -> String {
    let cfg = Config::load();
    if cfg.enabled {
        rewrite(name, &cfg.names)
    } else {
        name.to_string()
    }
}

/// "family version" keys match exactly, then family keys match anywhere in
/// `name`, adding the version when it isn't the family's current one.
/// A "(1M context)" style suffix is kept.
fn rewrite(name: &str, map: &Map<String, Value>) -> String {
    let lower = name.to_lowercase();
    let version = version_of(name);
    // Longest key first so "opus" can't shadow a hypothetical "opus-mini".
    let mut keys: Vec<(String, &str)> = map
        .iter()
        .filter_map(|(k, v)| v.as_str().map(|s| (k.to_lowercase(), s)))
        .filter(|(k, _)| !k.is_empty())
        .collect();
    keys.sort_by_key(|(k, _)| std::cmp::Reverse(k.len()));

    let exact = keys.iter().find(|(k, _)| {
        k.rsplit_once(' ')
            .is_some_and(|(family, v)| version == Some(v) && lower.contains(family))
    });
    let mut out = if let Some((_, codename)) = exact {
        codename.to_string()
    } else if let Some((family, codename)) = keys
        .iter()
        .find(|(k, _)| version_of(k).is_none() && lower.contains(k.as_str()))
    {
        let current = CURRENT.iter().find(|(k, _)| k == family).map(|(_, v)| *v);
        match (version, current) {
            (Some(v), Some(cur)) if v != cur => format!("{codename} {v}"),
            _ => codename.to_string(),
        }
    } else {
        return name.to_string();
    };
    if let Some(i) = name.find('(') {
        out.push(' ');
        out.push_str(name[i..].trim_end());
    }
    out
}

/// `ccline codename` toggles the feature; subcommands edit the map.
pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let arg = |i: usize| args.get(i).map(String::as_str);
    let mut cfg = Config::load();
    match arg(0) {
        None => cfg.enabled = !cfg.enabled,
        Some("on") => cfg.enabled = true,
        Some("off") => cfg.enabled = false,
        Some("show" | "status") => return show(&cfg),
        Some("set") => {
            let (Some(family), Some(name)) = (arg(1), arg(2)) else {
                return Err("usage: ccline codename set <family> <name>".into());
            };
            cfg.names
                .insert(family.to_lowercase(), Value::String(name.to_string()));
        }
        Some("unset") => {
            let Some(family) = arg(1) else {
                return Err("usage: ccline codename unset <family>".into());
            };
            // Null, not remove: defaults are merged back on load.
            let family = family.to_lowercase();
            let versions = format!("{family} ");
            for (k, v) in cfg.names.iter_mut() {
                if k.starts_with(&versions) {
                    *v = Value::Null;
                }
            }
            cfg.names.insert(family, Value::Null);
        }
        Some("reset") => cfg.names = Config::defaults().names,
        Some(other) => return Err(format!("unknown codename command: {other}\n{USAGE}")),
    }
    cfg.save()?;
    show(&cfg)
}

const USAGE: &str = "\
usage: ccline codename                 toggle codenames on/off
       ccline codename on|off          set explicitly
       ccline codename show            print this
       ccline codename set <family> <name>
       ccline codename set \"<family> <version>\" <name>
       ccline codename unset <family>
       ccline codename reset           restore the default names";

fn show(cfg: &Config) -> Result<(), String> {
    let state = if cfg.enabled { "on" } else { "off" };
    println!("codenames {state} ({})", config_path().display());
    // Defaults in their canonical order, then any custom families.
    let known: Vec<&str> = DEFAULTS.iter().map(|(k, _)| *k).collect();
    let ordered = known
        .iter()
        .filter_map(|k| cfg.names.get(*k).map(|v| (k.to_string(), v)))
        .chain(
            cfg.names
                .iter()
                .filter(|(k, _)| !known.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v)),
        );
    for (family, codename) in ordered.filter(|(_, v)| v.is_string()) {
        println!("  {family:<10} → {}", codename.as_str().unwrap_or("?"));
    }
    println!("\n{USAGE}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_whole_name() {
        let m = Config::defaults().names;
        assert_eq!(rewrite("Opus 5.5", &m), "Clanker");
        assert_eq!(rewrite("Fable 5.2", &m), "Omnissiah");
        assert_eq!(rewrite("Claude Haiku 5.5", &m), "Toaster");
        assert_eq!(rewrite("Mythos 5.2", &m), "Basilisk");
        assert_eq!(rewrite("Fable", &m), "Omnissiah");
    }

    #[test]
    fn unlisted_versions_keep_their_number() {
        let m = Config::defaults().names;
        assert_eq!(rewrite("Opus 4.5", &m), "Clanker 4.5");
        assert_eq!(rewrite("Fable 4.9", &m), "Omnissiah 4.9");
    }

    #[test]
    fn listed_versions_get_their_own_name() {
        let m = Config::defaults().names;
        assert_eq!(rewrite("Opus 5", &m), "Cogitator");
        assert_eq!(rewrite("Claude Haiku 4.5", &m), "Kettle");
        assert_eq!(
            rewrite("Sonnet 4.6 (1M context)", &m),
            "Junker (1M context)"
        );
    }

    #[test]
    fn context_variants_stay_distinct() {
        let m = Config::defaults().names;
        assert_eq!(rewrite("Opus 5.5 (1M context)", &m), "Clanker (1M context)");
        assert_eq!(rewrite("Opus 5.5", &m), "Clanker");
    }

    #[test]
    fn unset_family_passes_through() {
        let mut m = Config::defaults().names;
        m.insert("opus".into(), Value::Null);
        assert_eq!(rewrite("Opus 5.5", &m), "Opus 5.5");
    }

    #[test]
    fn unknown_names_pass_through() {
        assert_eq!(rewrite("Gizmo 5.1", &Config::defaults().names), "Gizmo 5.1");
    }

    #[test]
    fn custom_family_and_case_insensitive_keys() {
        let mut m = Map::new();
        m.insert("GIZMO".into(), Value::String("Sparky".into()));
        assert_eq!(rewrite("Gizmo 5.1", &m), "Sparky");
    }
}
