//! Build interop codecs for Ariadne. Pure library, no I/O beyond the strings/bytes handed in.
//!
//! * [`pob`]    – Path of Building PoE2 share codes (URL-safe base64 → zlib → XML), passive part parsed.
//! * [`character`] – gear, jewels and skill gems from the same codes.
//! * [`item_text`] – one item as the game copies it (Ctrl+C).
//! * [`build_file`] – GGG's in-game Build Planner `.build` JSON ("Version 1 (Experimental)").
//! * [`idmap`]  – string id (`strength89`) ↔ numeric hash (`skill`) mapping from GGG `data.json`.
//! * [`tree_url`] – passive tree URL, version 6 (PoB style). Version 7: see the TODO there.

pub mod build_file;
pub mod character;
pub mod idmap;
pub mod item_text;
pub mod pob;
pub mod tree_url;

/// Numeric passive node hash (GGG `skill`, PoB node id).
pub type NodeHash = u32;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("base64: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("zlib: {0}")]
    Zlib(#[from] std::io::Error),
    #[error("xml: {0}")]
    Xml(#[from] roxmltree::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Format(String),
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) mod b64 {
    use base64::{
        Engine,
        alphabet::URL_SAFE,
        engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig},
    };

    /// Lenient decoder (padding optional) and padded encoder, matching PoB's `+`→`-`, `/`→`_`.
    const DEC: GeneralPurpose = GeneralPurpose::new(
        &URL_SAFE,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    const ENC: GeneralPurpose = GeneralPurpose::new(&URL_SAFE, GeneralPurposeConfig::new());

    pub fn decode(s: &str) -> crate::Result<Vec<u8>> {
        // Pasted codes often carry whitespace/newlines; also accept the standard alphabet.
        let clean: String = s
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| match c {
                '+' => '-',
                '/' => '_',
                c => c,
            })
            .collect();
        Ok(DEC.decode(clean)?)
    }

    pub fn encode(b: &[u8]) -> String {
        ENC.encode(b)
    }
}

/// Attribute choices for the "attribute" passives (Strength/Dexterity/Intelligence), as node hashes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AttributeOverrides {
    pub strength: Vec<NodeHash>,
    pub dexterity: Vec<NodeHash>,
    pub intelligence: Vec<NodeHash>,
}

/// Format-neutral passive allocation shared by all codecs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Allocation {
    /// Nodes allocated regardless of weapon set.
    pub global: Vec<NodeHash>,
    /// Nodes of weapon sets 1..=3 (PoB2 supports a third set).
    pub weapon_sets: [Vec<NodeHash>; 3],
    pub attributes: AttributeOverrides,
}
