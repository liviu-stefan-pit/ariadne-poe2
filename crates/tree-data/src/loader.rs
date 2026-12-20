//! Pluggable tree sources. Anything that can produce a [`RawTree`] implements
//! [`TreeSource`]; the app only ever calls [`load`].
//!
//! Planned sources (TODO, pending the data-source research):
//! - a Path of Building PoE2 `tree.json` / `tree.lua` importer that maps its
//!   fields onto [`RawTree`];
//! - an extractor from game files (bundles / `.datc64` / `.psg`).

use std::fmt;
use std::path::PathBuf;

use crate::raw::RawTree;
use crate::tree::PassiveTree;

#[derive(Debug)]
pub enum LoadError {
    Io(std::io::Error),
    Parse(String),
    Invalid(String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Io(e) => write!(f, "I/O error: {e}"),
            LoadError::Parse(e) => write!(f, "parse error: {e}"),
            LoadError::Invalid(e) => write!(f, "invalid tree: {e}"),
        }
    }
}

impl std::error::Error for LoadError {}

impl From<std::io::Error> for LoadError {
    fn from(e: std::io::Error) -> Self {
        LoadError::Io(e)
    }
}

pub trait TreeSource {
    /// Human-readable description, shown in the UI.
    fn describe(&self) -> String;
    fn load_raw(&self) -> Result<RawTree, LoadError>;
}

/// Load and build a tree from any source.
pub fn load(source: &dyn TreeSource) -> Result<PassiveTree, LoadError> {
    let raw = source.load_raw()?;
    if raw.nodes.is_empty() {
        return Err(LoadError::Invalid("tree has no nodes".into()));
    }
    Ok(PassiveTree::build(raw))
}

/// Our canonical JSON format: a serialized [`RawTree`].
pub struct JsonFileSource {
    pub path: PathBuf,
}

impl TreeSource for JsonFileSource {
    fn describe(&self) -> String {
        format!("JSON file {}", self.path.display())
    }

    fn load_raw(&self) -> Result<RawTree, LoadError> {
        let bytes = std::fs::read(&self.path)?;
        parse_json(&bytes)
    }
}

pub fn parse_json(bytes: &[u8]) -> Result<RawTree, LoadError> {
    serde_json::from_slice(bytes).map_err(|e| LoadError::Parse(e.to_string()))
}

pub fn to_json(raw: &RawTree) -> String {
    serde_json::to_string(raw).expect("RawTree is always serializable")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthetic::{SyntheticParams, generate};

    #[test]
    fn json_round_trip() {
        let raw = generate(&SyntheticParams {
            rings: 2,
            ..Default::default()
        });
        let back = parse_json(to_json(&raw).as_bytes()).unwrap();
        assert_eq!(raw, back);
    }

    #[test]
    fn minimal_json_with_defaults() {
        let json = r#"{
            "constants": {"orbit_radii": [0, 82], "skills_per_orbit": [1, 6]},
            "groups": [{"id": 1, "x": 0, "y": 0}],
            "nodes": [
                {"id": 1, "group": 1, "flags": {"class_start": [0]}, "connections": [{"id": 2}]},
                {"id": 2, "group": 1, "orbit": 1, "orbit_index": 3, "name": "Strength", "stats": ["+5 Str"]}
            ]
        }"#;
        let tree = PassiveTree::build(parse_json(json.as_bytes()).unwrap());
        assert_eq!(tree.nodes.len(), 2);
        assert_eq!(tree.class_start(0), Some(0));
        let n = tree.node(1);
        assert!(
            (n.pos.y - 82.0).abs() < 1e-3,
            "slot 3 of 6 is straight down"
        );
    }

    #[test]
    fn empty_tree_is_rejected() {
        struct Empty;
        impl TreeSource for Empty {
            fn describe(&self) -> String {
                "empty".into()
            }
            fn load_raw(&self) -> Result<RawTree, LoadError> {
                Ok(RawTree::default())
            }
        }
        assert!(matches!(load(&Empty), Err(LoadError::Invalid(_))));
    }
}
