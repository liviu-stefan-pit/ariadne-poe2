//! Passive tree URL, version 6 (PoB-style binary layout, as PoB2 still emits it under a PoE1 prefix).
//!
//! Layout (base64url): `u32be version=6 | classId | (secondaryAsc<<2)|ascId | nodeCount, u16be*n |
//! clusterCount, u16be*n | masteryCount, (u16be effect, u16be node)*n`.
//! Weapon sets and attribute choices are not representable here.
//!
//! TODO(v7): GGG's API reference documents an official PoE2 URL "version 7", but its byte layout is
//! not in our research notes and could not be verified, so it is intentionally not implemented.

use crate::{Error, Result, b64};

pub const POB_URL_PREFIX: &str = "https://www.pathofexile.com/passive-skill-tree/";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TreeUrlV6 {
    pub class_id: u8,
    pub ascend_class_id: u8,
    pub secondary_ascend_class_id: u8,
    pub nodes: Vec<u16>,
    pub cluster_nodes: Vec<u16>,
    /// `(effect, node)` pairs.
    pub masteries: Vec<(u16, u16)>,
}

impl TreeUrlV6 {
    pub fn encode(&self) -> Result<String> {
        let mut b = vec![
            0,
            0,
            0,
            6,
            self.class_id,
            (self.secondary_ascend_class_id << 2) | (self.ascend_class_id & 3),
        ];
        let count = |n: usize| {
            u8::try_from(n)
                .map_err(|_| Error::Format("more than 255 entries in tree URL section".into()))
        };
        b.push(count(self.nodes.len())?);
        self.nodes.iter().for_each(|n| b.extend(n.to_be_bytes()));
        b.push(count(self.cluster_nodes.len())?);
        self.cluster_nodes
            .iter()
            .for_each(|n| b.extend(n.to_be_bytes()));
        b.push(count(self.masteries.len())?);
        for (e, n) in &self.masteries {
            b.extend(e.to_be_bytes());
            b.extend(n.to_be_bytes());
        }
        Ok(b64::encode(&b))
    }

    pub fn encode_url(&self) -> Result<String> {
        Ok(format!("{POB_URL_PREFIX}{}", self.encode()?))
    }

    /// Accepts a full URL or the bare payload.
    pub fn decode(s: &str) -> Result<Self> {
        let payload = s
            .trim()
            .rsplit('/')
            .next()
            .unwrap_or("")
            .split(['?', '#'])
            .next()
            .unwrap_or("");
        let b = b64::decode(payload)?;
        let mut r = Reader(&b);
        let ver = u32::from_be_bytes([r.u8()?, r.u8()?, r.u8()?, r.u8()?]);
        if ver != 6 {
            return Err(Error::Format(format!(
                "unsupported tree URL version {ver} (only 6 is implemented)"
            )));
        }
        let class_id = r.u8()?;
        let asc = r.u8()?;
        let mut out = TreeUrlV6 {
            class_id,
            ascend_class_id: asc & 3,
            secondary_ascend_class_id: asc >> 2,
            ..Default::default()
        };
        for _ in 0..r.u8()? {
            out.nodes.push(r.u16()?);
        }
        // Older/shorter URLs may stop here.
        if !r.0.is_empty() {
            for _ in 0..r.u8()? {
                out.cluster_nodes.push(r.u16()?);
            }
        }
        if !r.0.is_empty() {
            for _ in 0..r.u8()? {
                out.masteries.push((r.u16()?, r.u16()?));
            }
        }
        Ok(out)
    }
}

struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn u8(&mut self) -> Result<u8> {
        let (&f, rest) = self
            .0
            .split_first()
            .ok_or_else(|| Error::Format("truncated tree URL".into()))?;
        self.0 = rest;
        Ok(f)
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes([self.u8()?, self.u8()?]))
    }
}
