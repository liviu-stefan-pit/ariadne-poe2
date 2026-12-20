//! String id ↔ numeric hash mapping, built from GGG's `data.json` (`nodes.<hash>.{id, skill}`).

use crate::{Error, NodeHash, Result};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize)]
struct Data {
    #[serde(default)]
    classes: Vec<Class>,
    nodes: HashMap<String, DataNode>,
}
#[derive(Deserialize)]
struct Class {
    name: String,
    #[serde(default)]
    ascendancies: Vec<Asc>,
}
#[derive(Deserialize)]
struct Asc {
    id: String,
}
#[derive(Deserialize)]
struct DataNode {
    id: Option<String>,
    skill: Option<NodeHash>,
}

#[derive(Debug, Clone, Default)]
pub struct IdMap {
    by_string: HashMap<String, NodeHash>,
    by_hash: HashMap<NodeHash, String>,
    /// Class names in `data.json` order; the index is PoB's `classId`.
    pub class_names: Vec<String>,
    /// Per class (same index): ascendancy ids such as `Witch1`; index+1 is PoB's `ascendClassId`.
    pub ascendancies: Vec<Vec<String>>,
}

impl IdMap {
    pub fn from_data_json(json: &str) -> Result<Self> {
        let d: Data = serde_json::from_str(json)?;
        let mut m = IdMap::default();
        for (key, n) in d.nodes {
            let Some(id) = n.id else { continue };
            let hash = match n.skill {
                Some(h) => h,
                None => key
                    .parse()
                    .map_err(|_| Error::Format(format!("bad node key {key}")))?,
            };
            m.by_string.insert(id.clone(), hash);
            m.by_hash.insert(hash, id);
        }
        for c in d.classes {
            m.class_names.push(c.name);
            m.ascendancies
                .push(c.ascendancies.into_iter().map(|a| a.id).collect());
        }
        Ok(m)
    }
    pub fn hash(&self, string_id: &str) -> Option<NodeHash> {
        self.by_string.get(string_id).copied()
    }
    pub fn string_id(&self, hash: NodeHash) -> Option<&str> {
        self.by_hash.get(&hash).map(String::as_str)
    }
    pub fn len(&self) -> usize {
        self.by_hash.len()
    }
    pub fn is_empty(&self) -> bool {
        self.by_hash.is_empty()
    }
    /// `(class_id, ascend_class_id)` (PoB indices; 0 = no ascendancy) for an ascendancy id like `Warrior1`.
    pub fn class_of_ascendancy(&self, asc: &str) -> Option<(usize, usize)> {
        self.ascendancies
            .iter()
            .enumerate()
            .find_map(|(c, v)| v.iter().position(|a| a == asc).map(|i| (c, i + 1)))
    }
    pub fn ascendancy_id(&self, class_id: usize, ascend_class_id: usize) -> Option<&str> {
        let i = ascend_class_id.checked_sub(1)?;
        self.ascendancies.get(class_id)?.get(i).map(String::as_str)
    }
}
