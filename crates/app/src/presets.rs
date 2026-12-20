//! Filter presets: rules + manual hides + tags as small JSON files
//! (`*.ariadne-filter.json`). Manual hides are stored by GGG node id so they
//! survive tree versions; ids missing from a newer tree are reported on load.

use serde::{Deserialize, Serialize};

use crate::rules::RuleSpec;

pub const EXT: &str = ".ariadne-filter.json";

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
pub struct Preset {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub rules: Vec<RuleSpec>,
    /// Manually hidden nodes, by node id.
    #[serde(default)]
    pub hidden: Vec<u32>,
    /// Theme tag names (see `focus::TAGS`).
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub hide_by_tag: bool,
}

pub fn to_json(p: &Preset) -> String {
    serde_json::to_string_pretty(p).unwrap_or_default()
}

pub fn from_json(s: &str) -> Result<Preset, String> {
    serde_json::from_str(s).map_err(|e| e.to_string())
}

fn rule(text: &str) -> RuleSpec {
    RuleSpec {
        text: text.into(),
        enabled: true,
        fade: false,
        scope: Vec::new(),
    }
}

/// Examples shipped with the app.
pub fn builtins() -> Vec<Preset> {
    let named = |name: &str, rules: Vec<RuleSpec>| Preset {
        name: name.into(),
        rules,
        ..Default::default()
    };
    vec![
        named("No flask nodes", vec![rule("flask")]),
        named("No flask or charm nodes", vec![rule("flask OR charm")]),
        named(
            "No minion nodes",
            vec![rule("minion OR companion OR spectre")],
        ),
        named("Fade small nodes without life or energy shield", {
            let mut r = rule("NOT (life OR \"energy shield\")");
            r.fade = true;
            r.scope = vec!["small".into()];
            vec![r]
        }),
    ]
}

#[cfg(not(target_arch = "wasm32"))]
pub mod files {
    use std::path::{Path, PathBuf};

    use super::*;

    /// `%APPDATA%\Ariadne\filters` (or `~/.config/ariadne/filters`).
    pub fn dir() -> Option<PathBuf> {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|p| p.join("Ariadne"))
            .or_else(|| {
                std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config").join("ariadne"))
            })?;
        Some(base.join("filters"))
    }

    /// Saved presets, newest first.
    pub fn list() -> Vec<PathBuf> {
        let Some(dir) = dir() else { return Vec::new() };
        let Ok(rd) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut v: Vec<(std::time::SystemTime, PathBuf)> = rd
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(EXT))
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        v.sort_by_key(|e| std::cmp::Reverse(e.0));
        v.into_iter().map(|(_, p)| p).collect()
    }

    pub fn save(p: &Preset) -> Result<PathBuf, String> {
        let dir = dir().ok_or("no config directory")?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let safe: String = p
            .name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == ' ' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let path = dir.join(format!("{}{EXT}", safe.trim()));
        std::fs::write(&path, to_json(p)).map_err(|e| e.to_string())?;
        Ok(path)
    }

    pub fn load(path: &Path) -> Result<Preset, String> {
        let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
        let mut p = from_json(&text)?;
        if p.name.is_empty() {
            p.name = path
                .file_name()
                .map(|n| n.to_string_lossy().replace(EXT, ""))
                .unwrap_or_default();
        }
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_round_trips() {
        let p = Preset {
            name: "x".into(),
            hidden: vec![5, 9],
            tags: vec!["Cold".into()],
            ..builtins().remove(0)
        };
        let q = from_json(&to_json(&p)).unwrap();
        assert_eq!(
            (q.hidden, q.tags, q.rules.len()),
            (vec![5, 9], vec!["Cold".to_owned()], 1)
        );
    }
}
