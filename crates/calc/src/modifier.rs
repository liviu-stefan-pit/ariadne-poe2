//! The modifier system: a modifier is a typed value on a named stat ("Damage INC 10, projectile only"),
//! a [`ModDb`] holds them by name, and queries sum/multiply the ones whose flags and tags match.
//!
//! This mirrors Path of Building's ModStore/ModDB semantics, because PoB is the reference we check
//! against: `flags` must all be present in the query, `keyword_flags` match any (or all, with
//! `MatchAll`), tags make a modifier conditional or scale it.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// An interned modifier name ("Life", "Damage", "LightningMin", ...). See [`crate::data::Names`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct Name(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Base,
    Inc,
    More,
    Flag,
    Override,
    /// A keyed value, e.g. `SkillData {key: "LightningMin"}`.
    List,
    /// A kind the engine doesn't model (kept so it can be reported).
    Other,
}

impl Kind {
    pub fn parse(s: &str) -> Kind {
        match s {
            "BASE" => Kind::Base,
            "INC" => Kind::Inc,
            "MORE" => Kind::More,
            "FLAG" => Kind::Flag,
            "OVERRIDE" => Kind::Override,
            "LIST" => Kind::List,
            _ => Kind::Other,
        }
    }
}

/// A condition or scaling attached to a modifier.
#[derive(Clone, Debug, PartialEq)]
pub enum Tag {
    /// Value is multiplied by floor(multiplier / div), plus `base`, capped by `limit`.
    Multiplier {
        var: Box<str>,
        div: f64,
        base: f64,
        limit: Option<f64>,
    },
    /// Value is multiplied by floor(stat / div), plus `base`, capped by `limit`.
    PerStat {
        stat: Box<str>,
        div: f64,
        base: f64,
        limit: Option<f64>,
    },
    /// Applies only while the condition holds (or doesn't, with `neg`).
    Condition { var: Box<str>, neg: bool },
    /// Applies only to skills with (or without) the skill type.
    SkillType { id: u32, neg: bool },
    /// Applies while the enemy has any of these conditions (PoB's ActorCondition with actor "enemy").
    EnemyCondition { vars: Vec<Box<str>> },
    /// "Global" marks an item modifier as not local; it has no effect on evaluation.
    Global,
    /// Equipment slot restriction used by per-slot defence sums; evaluated as always-true here.
    SlotName,
    /// A tag the engine doesn't evaluate. A modifier carrying one is left out and reported.
    Unsupported(Box<str>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mod {
    pub name: Name,
    pub kind: Kind,
    pub value: f64,
    pub flags: u64,
    pub keyword_flags: u32,
    pub tags: Arc<[Tag]>,
    /// The key of a `List` modifier (e.g. which skill data field it sets).
    pub key: Option<Arc<str>>,
}

impl Mod {
    pub fn new(name: Name, kind: Kind, value: f64) -> Mod {
        Mod {
            name,
            kind,
            value,
            flags: 0,
            keyword_flags: 0,
            tags: Arc::from(Vec::new()),
            key: None,
        }
    }
    pub fn with_flags(mut self, flags: u64, keyword_flags: u32) -> Mod {
        self.flags = flags;
        self.keyword_flags = keyword_flags;
        self
    }
    pub fn with_tags(mut self, tags: Vec<Tag>) -> Mod {
        self.tags = Arc::from(tags);
        self
    }
    /// The first tag the engine can't evaluate, if any.
    pub fn unsupported(&self) -> Option<&str> {
        if self.kind == Kind::Other {
            return Some("modifier type");
        }
        self.tags.iter().find_map(|t| match t {
            Tag::Unsupported(s) => Some(&**s),
            _ => None,
        })
    }
}

pub const KEYWORD_MATCH_ALL: u32 = 0x4000_0000;

/// PoB's `MatchKeywordFlags`: any of the modifier's keywords, or all of them with `MatchAll`.
#[inline]
pub fn match_keyword_flags(query: u32, modifier: u32) -> bool {
    let mask = !KEYWORD_MATCH_ALL;
    let m = modifier & mask;
    let q = query & mask;
    if modifier & KEYWORD_MATCH_ALL != 0 {
        q & m == m
    } else {
        m == 0 || q & m != 0
    }
}

/// What a query is for: the skill's flags and keywords, plus per-query conditions (e.g. "this is the
/// critical hit pass").
#[derive(Clone, Debug, Default)]
pub struct Cfg {
    pub flags: u64,
    pub keyword_flags: u32,
    pub skill_cond: Vec<&'static str>,
    pub skill_types: Vec<u32>,
}

impl Cfg {
    pub fn with_cond(&self, cond: &'static str) -> Cfg {
        let mut c = self.clone();
        c.skill_cond.push(cond);
        c
    }
}

/// Fast hasher for small integer keys.
#[derive(Default, Clone, Copy)]
pub struct IdHasher(u64);
impl std::hash::Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 << 8 | b as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
    }
    fn write_u32(&mut self, n: u32) {
        self.0 = (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}
pub type IdBuild = std::hash::BuildHasherDefault<IdHasher>;

/// Modifiers by name, plus the state their tags read: multipliers, conditions and computed stats.
#[derive(Clone, Default, Debug)]
pub struct ModDb {
    mods: HashMap<Name, Vec<Mod>, IdBuild>,
    /// Per name, a bit per [`Kind`] the engine has queried. Modifiers the engine never asks for are
    /// effects it doesn't model; [`ModDb::unread`] lists them so they are reported, never silently lost.
    read: RefCell<Vec<u8>>,
    pub multipliers: HashMap<Box<str>, f64>,
    pub conditions: HashSet<Box<str>>,
    /// Conditions on the enemy (from the configuration), read by enemy-condition tags.
    pub enemy_conditions: HashSet<Box<str>>,
    pub stats: HashMap<Box<str>, f64>,
}

impl ModDb {
    pub fn new() -> ModDb {
        ModDb::default()
    }

    pub fn add(&mut self, m: Mod) {
        self.mods.entry(m.name).or_default().push(m);
    }

    pub fn mods(&self, name: Name) -> &[Mod] {
        self.mods.get(&name).map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// `mods`, recording that the engine asked for this name and kind.
    fn read(&self, name: Name, kind: Kind) -> &[Mod] {
        let i = name.0 as usize;
        let mut read = self.read.borrow_mut();
        if read.len() <= i {
            read.resize(i + 1, 0);
        }
        read[i] |= 1 << kind as u8;
        self.mods(name)
    }

    /// Modifiers whose name and kind the engine never queried.
    pub fn unread(&self) -> impl Iterator<Item = &Mod> {
        let read = self.read.borrow().clone();
        self.mods
            .iter()
            .flat_map(|(n, v)| v.iter().map(move |m| (n, m)))
            .filter(move |(n, m)| {
                read.get(n.0 as usize)
                    .is_none_or(|bits| bits & (1 << m.kind as u8) == 0)
            })
            .map(|(_, m)| m)
    }

    pub fn len(&self) -> usize {
        self.mods.values().map(Vec::len).sum()
    }
    pub fn is_empty(&self) -> bool {
        self.mods.is_empty()
    }
}

/// A stack of databases queried together (PoB's parent chain): the skill's own modifiers on top of the
/// player's. Tag state (multipliers, conditions, stats) is read from the first database.
#[derive(Clone, Copy)]
pub struct Query<'a> {
    pub dbs: &'a [&'a ModDb],
    /// Names of `Condition:<var>` and `Multiplier:<var>` flags/values, resolved lazily.
    pub names: &'a crate::data::Names,
}

#[inline]
fn matches(m: &Mod, kind: Kind, cfg: Option<&Cfg>) -> bool {
    if m.kind != kind {
        return false;
    }
    let (flags, kw) = cfg.map(|c| (c.flags, c.keyword_flags)).unwrap_or((0, 0));
    flags & m.flags == m.flags && match_keyword_flags(kw, m.keyword_flags)
}

impl<'a> Query<'a> {
    pub fn new(dbs: &'a [&'a ModDb], names: &'a crate::data::Names) -> Query<'a> {
        Query { dbs, names }
    }

    fn state(&self) -> &ModDb {
        self.dbs[0]
    }

    fn each(&self, name: Name, kind: Kind, cfg: Option<&Cfg>, mut f: impl FnMut(&Mod, f64)) {
        for db in self.dbs {
            for m in db.read(name, kind) {
                if matches(m, kind, cfg)
                    && let Some(v) = self.eval(m, cfg)
                {
                    f(m, v)
                }
            }
        }
    }

    /// Value of a modifier after its tags, or None if a tag excludes it.
    pub fn eval(&self, m: &Mod, cfg: Option<&Cfg>) -> Option<f64> {
        let mut value = m.value;
        for tag in m.tags.iter() {
            match tag {
                Tag::Multiplier {
                    var,
                    div,
                    base,
                    limit,
                } => {
                    let mut mult = (self.multiplier(var, cfg) / div + 0.0001).floor();
                    if let Some(l) = limit {
                        mult = mult.min(*l);
                    }
                    value = value * mult + base;
                }
                Tag::PerStat {
                    stat,
                    div,
                    base,
                    limit,
                } => {
                    let s = self.state().stats.get(stat).copied().unwrap_or(0.0);
                    let mut mult = (s / div + 0.0001).floor();
                    if let Some(l) = limit {
                        mult = mult.min(*l);
                    }
                    value = value * mult + base;
                }
                Tag::Condition { var, neg } => {
                    let mut hit = self.condition(var, cfg);
                    if *neg {
                        hit = !hit;
                    }
                    if !hit {
                        return None;
                    }
                }
                Tag::SkillType { id, neg } => {
                    let has = cfg.is_some_and(|c| c.skill_types.contains(id));
                    if has == *neg {
                        return None;
                    }
                }
                Tag::EnemyCondition { vars } => {
                    if !vars
                        .iter()
                        .any(|v| self.state().enemy_conditions.contains(v))
                    {
                        return None;
                    }
                }
                Tag::Global | Tag::SlotName => {}
                Tag::Unsupported(_) => return None,
            }
        }
        Some(value)
    }

    pub fn condition(&self, var: &str, cfg: Option<&Cfg>) -> bool {
        if cfg.is_some_and(|c| c.skill_cond.contains(&var)) {
            return true;
        }
        if self.state().conditions.contains(var) {
            return true;
        }
        match self.names.get(&format!("Condition:{var}")) {
            Some(n) => self.flag(cfg, &[n]),
            None => false,
        }
    }

    pub fn multiplier(&self, var: &str, cfg: Option<&Cfg>) -> f64 {
        let fixed = self.state().multipliers.get(var).copied().unwrap_or(0.0);
        let summed = match self.names.get(&format!("Multiplier:{var}")) {
            Some(n) => self.sum(Kind::Base, cfg, &[n]),
            None => 0.0,
        };
        fixed + summed
    }

    pub fn sum(&self, kind: Kind, cfg: Option<&Cfg>, names: &[Name]) -> f64 {
        let mut total = 0.0;
        for &n in names {
            self.each(n, kind, cfg, |_, v| total += v);
        }
        total
    }

    /// Product of (1 + value/100) over MORE modifiers. Like PoB, each name's product within each database
    /// is rounded to 2 decimals before multiplying (so 30% more and 25% more under different names give
    /// 1.3 * 1.25 = 1.625, not round(1.625) = 1.63).
    pub fn more(&self, cfg: Option<&Cfg>, names: &[Name]) -> f64 {
        let mut result = 1.0;
        for db in self.dbs {
            for &n in names {
                let mut product = 1.0;
                for m in db.read(n, Kind::More) {
                    if matches(m, Kind::More, cfg)
                        && let Some(v) = self.eval(m, cfg)
                    {
                        product *= 1.0 + v / 100.0;
                    }
                }
                result *= round_to(product, 2);
            }
        }
        result
    }

    pub fn flag(&self, cfg: Option<&Cfg>, names: &[Name]) -> bool {
        let mut any = false;
        for &n in names {
            self.each(n, Kind::Flag, cfg, |_, v| any |= v != 0.0);
        }
        any
    }

    pub fn override_value(&self, cfg: Option<&Cfg>, names: &[Name]) -> Option<f64> {
        let mut out = None;
        for &n in names {
            self.each(n, Kind::Override, cfg, |_, v| {
                if out.is_none() {
                    out = Some(v)
                }
            });
        }
        out
    }

    /// `List` modifiers of a name as (key, value) pairs.
    pub fn list(&self, cfg: Option<&Cfg>, name: Name) -> Vec<(Arc<str>, f64)> {
        let mut out = Vec::new();
        self.each(name, Kind::List, cfg, |m, v| {
            if let Some(k) = &m.key {
                out.push((k.clone(), v));
            }
        });
        out
    }

    /// (1 + INC/100) * MORE, PoB's `calcLib.mod`.
    pub fn modifier(&self, cfg: Option<&Cfg>, names: &[Name]) -> f64 {
        (1.0 + self.sum(Kind::Inc, cfg, names) / 100.0) * self.more(cfg, names)
    }

    /// BASE * (1 + INC/100) * MORE, PoB's `calcLib.val`.
    pub fn val(&self, cfg: Option<&Cfg>, name: Name) -> f64 {
        let base = self.sum(Kind::Base, cfg, &[name]);
        if base == 0.0 {
            0.0
        } else {
            base * self.modifier(cfg, &[name])
        }
    }
}

/// PoB's `round(x, n)`: half away from zero is not used; it floors x * 10^n + 0.5.
#[inline]
pub fn round_to(x: f64, places: i32) -> f64 {
    let p = 10f64.powi(places);
    (x * p + 0.5).floor() / p
}

/// PoB's `round(x)`.
#[inline]
pub fn round(x: f64) -> f64 {
    (x + 0.5).floor()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> crate::data::Names {
        let mut n = crate::data::Names::default();
        for s in [
            "Damage",
            "Speed",
            "Life",
            "Multiplier:Level",
            "Condition:Foo",
        ] {
            n.intern(s);
        }
        n
    }

    #[test]
    fn flags_must_all_match_and_keywords_any() {
        let names = names();
        let dmg = names.get("Damage").unwrap();
        let mut db = ModDb::new();
        db.add(Mod::new(dmg, Kind::Inc, 10.0).with_flags(0x400, 0)); // projectile
        db.add(Mod::new(dmg, Kind::Inc, 20.0).with_flags(0x2, 0)); // spell
        db.add(Mod::new(dmg, Kind::Inc, 5.0).with_flags(0, 0x80 | 0x20)); // lightning or fire
        let dbs = [&db];
        let q = Query::new(&dbs, &names);
        let proj_attack = Cfg {
            flags: 0x400 | 0x1,
            keyword_flags: 0x80,
            ..Cfg::default()
        };
        assert_eq!(q.sum(Kind::Inc, Some(&proj_attack), &[dmg]), 15.0);
        assert_eq!(q.sum(Kind::Inc, None, &[dmg]), 0.0);
    }

    #[test]
    fn multiplier_tag_and_more_rounding() {
        let names = names();
        let life = names.get("Life").unwrap();
        let mut db = ModDb::new();
        db.multipliers.insert("Level".into(), 90.0);
        db.add(
            Mod::new(life, Kind::Base, 12.0).with_tags(vec![Tag::Multiplier {
                var: "Level".into(),
                div: 1.0,
                base: 16.0,
                limit: None,
            }]),
        );
        db.add(Mod::new(life, Kind::More, 10.0));
        db.add(Mod::new(life, Kind::More, 10.0));
        let dbs = [&db];
        let q = Query::new(&dbs, &names);
        assert_eq!(q.sum(Kind::Base, None, &[life]), 1096.0);
        assert_eq!(q.more(None, &[life]), 1.21);
    }

    #[test]
    fn condition_from_skill_cond_or_flag() {
        let names = names();
        let dmg = names.get("Damage").unwrap();
        let mut db = ModDb::new();
        db.add(
            Mod::new(dmg, Kind::More, 100.0).with_tags(vec![Tag::Condition {
                var: "CriticalStrike".into(),
                neg: false,
            }]),
        );
        let dbs = [&db];
        let q = Query::new(&dbs, &names);
        let cfg = Cfg::default();
        assert_eq!(q.more(Some(&cfg), &[dmg]), 1.0);
        assert_eq!(q.more(Some(&cfg.with_cond("CriticalStrike")), &[dmg]), 2.0);
    }
}
