//! Path of Building PoE2 share codes: `base64url(zlib(xml))`.
//!
//! Only the passive-tree part of the XML is parsed here (`<Tree><Spec …>`; see [`crate::character`] for
//! gear and gems); the full XML is kept verbatim in [`PobBuild::xml`] so re-encoding is lossless.
//! Checked against saves written by PoB2 0.27: `Spec nodes` lists every node, including those that
//! `WeaponSet1..3` then assign to a weapon set, and `AttributeOverride` sits inside `Overrides`.

use crate::{Allocation, AttributeOverrides, Error, NodeHash, Result, b64};
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use std::io::{Read, Write};

pub fn decode_code(code: &str) -> Result<String> {
    let bytes = b64::decode(code)?;
    let mut xml = String::new();
    ZlibDecoder::new(&bytes[..]).read_to_string(&mut xml)?;
    Ok(xml)
}

pub fn encode_code(xml: &str) -> Result<String> {
    let mut e = ZlibEncoder::new(Vec::new(), Compression::default());
    e.write_all(xml.as_bytes())?;
    Ok(b64::encode(&e.finish()?))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PobSpec {
    pub title: Option<String>,
    pub tree_version: Option<String>,
    pub class_id: usize,
    pub ascend_class_id: usize,
    /// GGG's ascendancy id ("Ranger3"). Preferred over `ascend_class_id`, which counts only
    /// released ascendancies.
    pub ascendancy_id: Option<String>,
    pub secondary_ascend_class_id: usize,
    /// Nodes that count for every weapon set.
    pub nodes: Vec<NodeHash>,
    pub weapon_sets: [Vec<NodeHash>; 3],
    pub attributes: AttributeOverrides,
    /// Raw `<URL>` text if present (see [`crate::tree_url`]).
    pub url: Option<String>,
}

impl PobSpec {
    pub fn allocation(&self) -> Allocation {
        Allocation {
            global: self.nodes.clone(),
            weapon_sets: self.weapon_sets.clone(),
            attributes: self.attributes.clone(),
        }
    }

    /// Serialise as a `<Spec>` element (for building a fresh PoB XML; existing XML is never rewritten).
    pub fn to_xml(&self) -> String {
        let list = |v: &[NodeHash]| v.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        let mut all = self.nodes.clone();
        all.extend(self.weapon_sets.iter().flatten());
        all.sort_unstable();
        all.dedup();
        let mut s = format!(
            "<Spec title=\"{}\" treeVersion=\"{}\" classId=\"{}\" ascendClassId=\"{}\" ascendancyInternalId=\"{}\" secondaryAscendClassId=\"{}\" nodes=\"{}\">",
            esc(self.title.as_deref().unwrap_or("Default")),
            esc(self.tree_version.as_deref().unwrap_or("")),
            self.class_id,
            self.ascend_class_id,
            esc(self.ascendancy_id.as_deref().unwrap_or("")),
            self.secondary_ascend_class_id,
            list(&all)
        );
        for (i, w) in self
            .weapon_sets
            .iter()
            .enumerate()
            .filter(|(_, w)| !w.is_empty())
        {
            s += &format!("<WeaponSet{} nodes=\"{}\"/>", i + 1, list(w));
        }
        let a = &self.attributes;
        if !(a.strength.is_empty() && a.dexterity.is_empty() && a.intelligence.is_empty()) {
            s += &format!(
                "<Overrides><AttributeOverride strNodes=\"{}\" dexNodes=\"{}\" intNodes=\"{}\"/></Overrides>",
                list(&a.strength),
                list(&a.dexterity),
                list(&a.intelligence)
            );
        }
        s + "</Spec>"
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PobBuild {
    /// The complete original XML, untouched.
    pub xml: String,
    pub specs: Vec<PobSpec>,
    /// 0-based index into `specs` (PoB stores `activeSpec` 1-based).
    pub active_spec: usize,
}

impl PobBuild {
    pub fn from_code(code: &str) -> Result<Self> {
        Self::from_xml(decode_code(code)?)
    }

    pub fn from_xml(xml: String) -> Result<Self> {
        let doc = roxmltree::Document::parse(&xml)?;
        let tree = doc.descendants().find(|n| n.has_tag_name("Tree"));
        let active_spec = tree
            .and_then(|t| t.attribute("activeSpec"))
            .and_then(|v| v.parse::<usize>().ok())
            .map_or(0, |v| v.saturating_sub(1));
        let specs = tree
            .into_iter()
            .flat_map(|t| t.children().filter(|n| n.has_tag_name("Spec")))
            .map(|s| parse_spec(&s))
            .collect::<Result<Vec<_>>>()?;
        Ok(PobBuild {
            xml,
            specs,
            active_spec,
        })
    }

    pub fn active(&self) -> Option<&PobSpec> {
        self.specs
            .get(self.active_spec)
            .or_else(|| self.specs.first())
    }

    /// Re-encode the original XML (lossless).
    pub fn to_code(&self) -> Result<String> {
        encode_code(&self.xml)
    }

    /// A minimal fresh PoB2 document containing a single spec.
    pub fn from_spec(spec: PobSpec) -> Self {
        let xml = format!(
            "<PathOfBuilding2><Build level=\"1\"/><Tree activeSpec=\"1\">{}</Tree></PathOfBuilding2>",
            spec.to_xml()
        );
        PobBuild {
            xml,
            specs: vec![spec],
            active_spec: 0,
        }
    }
}

fn ids(s: Option<&str>) -> Result<Vec<NodeHash>> {
    s.unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| {
            p.parse()
                .map_err(|_| Error::Format(format!("bad node id '{p}'")))
        })
        .collect()
}

fn num(n: &roxmltree::Node, a: &str) -> usize {
    n.attribute(a).and_then(|v| v.parse().ok()).unwrap_or(0)
}

fn parse_spec(s: &roxmltree::Node) -> Result<PobSpec> {
    let mut spec = PobSpec {
        title: s.attribute("title").map(str::to_owned),
        tree_version: s.attribute("treeVersion").map(str::to_owned),
        class_id: num(s, "classId"),
        ascend_class_id: num(s, "ascendClassId"),
        ascendancy_id: s
            .attribute("ascendancyInternalId")
            .filter(|a| !a.is_empty())
            .map(str::to_owned),
        secondary_ascend_class_id: num(s, "secondaryAscendClassId"),
        nodes: ids(s.attribute("nodes"))?,
        ..Default::default()
    };
    for c in s.descendants().filter(|c| c.is_element()) {
        match c.tag_name().name() {
            "URL" => spec.url = c.text().map(|t| t.trim().to_owned()),
            "AttributeOverride" => {
                spec.attributes = AttributeOverrides {
                    strength: ids(c.attribute("strNodes"))?,
                    dexterity: ids(c.attribute("dexNodes"))?,
                    intelligence: ids(c.attribute("intNodes"))?,
                }
            }
            t => {
                if let Some(i) = t
                    .strip_prefix("WeaponSet")
                    .and_then(|n| n.parse::<usize>().ok())
                    .filter(|i| (1..=3).contains(i))
                {
                    spec.weapon_sets[i - 1] = ids(c.attribute("nodes"))?;
                }
            }
        }
    }
    let sets = &spec.weapon_sets;
    spec.nodes.retain(|n| !sets.iter().any(|s| s.contains(n)));
    Ok(spec)
}
