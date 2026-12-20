//! Point budgets: how many passive, ascendancy and weapon-set points a
//! character has. Kept as plain, serializable data so a config file or a
//! future data pack can replace the defaults.

use serde::{Deserialize, Serialize};

/// Passive points granted by campaign quests, by the character level at
/// which the act that grants them is usually finished: `(level, total)`.
///
/// UNVERIFIED: taken from Path of Building PoE2 (`Build.lua`); no primary
/// GGG source lists it.
pub const QUEST_POINTS_BY_LEVEL: &[(u32, u32)] = &[
    (1, 0),
    (16, 4),
    (33, 8),
    (46, 12),
    (54, 16),
    (61, 20),
    (65, 24),
];

/// Ascendancy points: two per Ascension Trial difficulty, up to 8.
pub const MAX_ASCENDANCY_POINTS: u32 = 8;

/// Most weapon sets a character can use (a third one comes from e.g. Master
/// at Arms "Manifold Master").
pub const MAX_WEAPON_SETS: u8 = 3;

/// Point limits before node grants (Oracle "Passive Point", Witchhunter
/// "Weapon Master", ...), which [`crate::Allocation::points`] adds on top.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointBudget {
    /// Regular passive points.
    pub passive: u32,
    pub ascendancy: u32,
    /// Weapon-set points, available to each weapon set separately.
    pub weapon_set: u32,
    /// Number of weapon sets that can hold points (2 normally, at most 3).
    pub weapon_sets: u8,
}

impl PointBudget {
    /// Budget of a character at `level` (1..=100) with every quest reward
    /// taken so far and all ascendancy points.
    ///
    /// UNVERIFIED: follows Path of Building PoE2: one point per level after
    /// the first plus quest points (123 at level 100), and weapon-set points
    /// equal to quest points (24 at the end of the campaign).
    pub fn at_level(level: u32) -> Self {
        let level = level.clamp(1, 100);
        let quest = QUEST_POINTS_BY_LEVEL
            .iter()
            .rev()
            .find(|(l, _)| level >= *l)
            .map_or(0, |&(_, q)| q);
        Self {
            passive: level - 1 + quest,
            ascendancy: MAX_ASCENDANCY_POINTS,
            weapon_set: quest,
            weapon_sets: 2,
        }
    }
}

impl Default for PointBudget {
    /// Level 100 with every quest done: 123 passive, 8 ascendancy, 24 weapon-set points.
    fn default() -> Self {
        Self::at_level(100)
    }
}

/// Which point pool a node draws from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointKind {
    Passive,
    Ascendancy,
    /// Weapon set 1..=3.
    WeaponSet(u8),
}

/// Points spent and available, with node grants applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Points {
    /// Global main-tree nodes plus the largest weapon set (weapon-set nodes
    /// also use regular points, but only the fullest set counts).
    pub passive_spent: i32,
    pub passive_max: i32,
    pub ascendancy_spent: i32,
    pub ascendancy_max: i32,
    /// Nodes in weapon sets 1..=3.
    pub weapon_set_spent: [i32; 3],
    /// Limit for each weapon set.
    pub weapon_set_max: i32,
}

impl Points {
    /// First pool that is overspent, if any.
    pub fn over_budget(&self) -> Option<PointKind> {
        if self.ascendancy_spent > self.ascendancy_max {
            return Some(PointKind::Ascendancy);
        }
        if let Some(k) = self
            .weapon_set_spent
            .iter()
            .position(|&s| s > self.weapon_set_max)
        {
            return Some(PointKind::WeaponSet(k as u8 + 1));
        }
        (self.passive_spent > self.passive_max).then_some(PointKind::Passive)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_100_budget() {
        let b = PointBudget::default();
        assert_eq!((b.passive, b.ascendancy, b.weapon_set), (123, 8, 24));
        assert_eq!(PointBudget::at_level(1).passive, 0);
        assert_eq!(PointBudget::at_level(33).passive, 32 + 8);
    }
}
