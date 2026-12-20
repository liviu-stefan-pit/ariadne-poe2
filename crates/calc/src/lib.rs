//! Ariadne's damage and defence calculator.
//!
//! Pure Rust, no UI and no I/O beyond loading the data folder, so it builds for wasm. The modifier
//! system ([`modifier`]) and pipeline ([`calc`]) are code; everything about specific skills, items and
//! passives is data exported from a local Path of Building clone ([`data`]), so supporting another skill
//! is mostly a matter of data, plus whatever mechanics it uses that the pipeline doesn't model yet.
//!
//! Checked against headless Path of Building: see `tools/pob-oracle` and `docs/calc-feasibility.md`.

pub mod calc;
pub mod data;
pub mod item;
pub mod modifier;
pub mod reference;
pub mod skill;

pub use calc::{Character, Config, Output, Prepared, calculate, calculate_with, prepare};
pub use data::GameData;

use std::path::{Path, PathBuf};

/// Find the exported data folder: `$ARIADNE_POB_EXPORT`, else the first `data/pob-export` above `start`.
pub fn find_export_dir(start: &Path) -> Option<PathBuf> {
    if let Ok(p) = std::env::var("ARIADNE_POB_EXPORT") {
        return Some(PathBuf::from(p));
    }
    start
        .ancestors()
        .map(|a| a.join("data").join("pob-export"))
        .find(|p| p.join("enums.json").is_file())
}
