//! Passive skill tree data: serializable source model ([`raw`]), runtime tree
//! with precomputed geometry ([`tree`]), orbit math ([`geometry`]), pluggable
//! loaders ([`loader`]) and a synthetic generator ([`synthetic`]).

pub mod ascendancy;
pub mod geometry;
pub mod ggg;
pub mod loader;
pub mod raw;
pub mod stats;
pub mod synthetic;
pub mod tree;

pub use geometry::{EdgeShape, Pos};
pub use ggg::GggExportSource;
pub use loader::{JsonFileSource, LoadError, TreeSource, load};
pub use raw::{
    AscendancyDef, ClassDef, Connection, Constants, NodeFlags, NodeId, PointGrants, RawGroup,
    RawNode, RawTree, SkillOverride,
};
pub use synthetic::{SyntheticParams, SyntheticSource};
pub use tree::{Edge, Group, Node, NodeIdx, NodeKind, PassiveTree};
