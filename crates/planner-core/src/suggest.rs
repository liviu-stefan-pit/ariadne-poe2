//! Optional node suggestions (roadmap package O, stage 1).
//!
//! Deterministic, no AI. Two parts:
//!
//! - [`suggest`] finds every node a short path away from the allocation and
//!   asks a [`Scorer`] what the path is worth. Candidates are ranked by
//!   `gain / points spent`.
//! - [`HeuristicScorer`] (stage 1) says how well a path *fits* the build: it
//!   reads the stat lines of the allocated nodes (via `tree_data::stats`),
//!   weights themes (projectile, attack speed, a weapon type, an element, rare
//!   skill-ish words...) into a profile and scores paths by profile match.
//!   It only says a node fits, never that it is strongest.
//!
//! SEAM for stage 2: the calc engine implements [`Scorer`] with real damage /
//! EHP gain per path and drops in unchanged; `suggest` does not care.
//!
//! Safety rules: keystones are never suggested nor pathed through, ascendancy
//! nodes are not suggested (separate point pool), nodes with drawbacks are
//! scored down, and a defence-balance term is kept small and separate.

use std::collections::HashMap;

use tree_data::stats::parse_stat;
use tree_data::{NodeIdx, NodeKind, PassiveTree};

use crate::Allocation;

/// Most points away a suggestion may be.
pub const MAX_COST: u8 = 8;

/// What a scorer says about a path.
#[derive(Debug, Clone)]
pub struct Scored {
    /// Total worth of the path (all nodes it allocates). Units are the
    /// scorer's own; only comparisons between paths of one run matter.
    pub gain: f32,
    /// Human-readable reasons, most important first ("projectile damage").
    pub reasons: Vec<String>,
}

/// Rates paths. Stage 1 is [`HeuristicScorer`]; stage 2 is the calc engine.
pub trait Scorer {
    /// Called once per recompute with the current allocation. `Err` carries a
    /// message for the user ("nothing to base suggestions on yet").
    fn begin(&mut self, tree: &PassiveTree, alloc: &Allocation) -> Result<(), String>;
    /// Worth of allocating `path` (ordered outward, last = the target).
    /// `None` = not a useful suggestion.
    fn score(&self, tree: &PassiveTree, path: &[NodeIdx]) -> Option<Scored>;
}

#[derive(Debug, Clone)]
pub struct Suggestion {
    pub node: NodeIdx,
    /// Nodes to allocate, outward from the allocation, ending at `node`.
    pub path: Vec<NodeIdx>,
    pub cost: u8,
    pub gain: f32,
    pub per_point: f32,
    /// e.g. "matches projectile damage + attack speed, 3 points away".
    pub reason: String,
}

#[derive(Debug, Clone, Default)]
pub struct Suggestions {
    pub items: Vec<Suggestion>,
    /// Why the list is empty (or short), if the scorer or budget says so.
    pub note: Option<String>,
}

/// Whether `n` may be offered as a suggestion target.
fn eligible_target(tree: &PassiveTree, n: NodeIdx) -> bool {
    matches!(tree.node(n).kind(), NodeKind::Normal | NodeKind::Notable)
}

/// Top `limit` suggestions for the main tree, by gain per point.
pub fn suggest(
    tree: &PassiveTree,
    alloc: &Allocation,
    scorer: &mut dyn Scorer,
    limit: usize,
) -> Suggestions {
    let mut out = Suggestions::default();
    if let Err(msg) = scorer.begin(tree, alloc) {
        out.note = Some(msg);
        return out;
    }
    let pts = alloc.points(tree);
    let room = (pts.passive_max - pts.passive_spent).clamp(0, i32::from(MAX_COST)) as u8;
    if room == 0 {
        out.note = Some("No passive points left to spend.".into());
        return out;
    }

    // Multi-source BFS from every active main-tree node, depth limited.
    let n = tree.nodes.len();
    let mut dist = vec![u8::MAX; n];
    let mut prev = vec![NodeIdx::MAX; n];
    let mut queue = std::collections::VecDeque::new();
    for a in alloc.iter() {
        if tree.node(a).ascendancy.is_none() && alloc.is_active(a) {
            dist[a as usize] = 0;
            queue.push_back(a);
        }
    }
    while let Some(cur) = queue.pop_front() {
        let d = dist[cur as usize];
        if d >= room {
            continue;
        }
        for &next in tree.neighbors(cur) {
            let nd = tree.node(next);
            if dist[next as usize] != u8::MAX
                || nd.ascendancy.is_some()
                || nd.flags.keystone
                || !alloc.traversable(tree, next)
            {
                continue;
            }
            dist[next as usize] = d + 1;
            prev[next as usize] = cur;
            queue.push_back(next);
        }
    }

    let mut ranked: Vec<Suggestion> = Vec::new();
    let mut path = Vec::new();
    for t in 0..n as NodeIdx {
        let d = dist[t as usize];
        if d == 0 || d == u8::MAX || !eligible_target(tree, t) {
            continue;
        }
        path.clear();
        let mut at = t;
        while dist[at as usize] != 0 {
            path.push(at);
            at = prev[at as usize];
        }
        path.reverse();
        let Some(s) = scorer.score(tree, &path) else {
            continue;
        };
        if s.gain <= 0.0 {
            continue;
        }
        ranked.push(Suggestion {
            node: t,
            path: path.clone(),
            cost: d,
            gain: s.gain,
            per_point: s.gain / f32::from(d) * 0.92f32.powi(i32::from(d) - 1),
            reason: describe(&s.reasons, d),
        });
    }
    ranked.sort_by(|a, b| {
        b.per_point
            .total_cmp(&a.per_point)
            .then(a.cost.cmp(&b.cost))
            .then(a.node.cmp(&b.node))
    });
    // Quality bar: nothing far weaker than the best pick.
    let floor = ranked.first().map_or(0.0, |b| b.per_point * 0.15);
    for cand in ranked {
        if cand.per_point < floor {
            break;
        }
        if out.items.len() == limit {
            break;
        }
        // One suggestion per route: skip nodes on, or beyond, a picked path.
        let overlaps = out
            .items
            .iter()
            .any(|p| p.path.contains(&cand.node) || cand.path.contains(&p.node));
        if !overlaps {
            out.items.push(cand);
        }
    }
    if out.items.is_empty() {
        out.note = Some(format!(
            "Nothing within {room} points fits this build well."
        ));
    }
    out
}

fn describe(reasons: &[String], cost: u8) -> String {
    let away = if cost == 1 {
        "1 point away".to_owned()
    } else {
        format!("{cost} points away")
    };
    if reasons.is_empty() {
        away
    } else {
        format!("{}, {away}", reasons.join(" "))
    }
}

// ---------------------------------------------------------------------------
// Heuristic scorer
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    None,
    /// How damage is delivered: mostly exclusive between builds.
    Delivery,
    /// Weapon type: exclusive between builds.
    Weapon,
}

struct Theme {
    name: &'static str,
    /// Words / phrases. A trailing `*` means "starts with".
    words: &'static [&'static str],
    /// How telling a match is (generic words like "damage" are low).
    spec: f32,
    group: Group,
}

const fn th(name: &'static str, words: &'static [&'static str], spec: f32, group: Group) -> Theme {
    Theme {
        name,
        words,
        spec,
        group,
    }
}

const THEMES: &[Theme] = &[
    th("projectile damage", &["projectile*"], 1.0, Group::Delivery),
    th("melee damage", &["melee"], 1.0, Group::Delivery),
    th("spell damage", &["spell*"], 1.0, Group::Delivery),
    th(
        "minions",
        &["minion*", "companion*", "spectre*"],
        1.0,
        Group::Delivery,
    ),
    th("attacks", &["attack*"], 0.5, Group::None),
    th("damage", &["damage"], 0.2, Group::None),
    th("attack speed", &["attack speed"], 0.9, Group::None),
    th("cast speed", &["cast speed"], 0.9, Group::None),
    th("critical hits", &["critical*"], 0.9, Group::None),
    th("fire", &["fire", "ignite*", "burn*"], 0.8, Group::None),
    th(
        "cold",
        &["cold", "freeze*", "chill*", "frozen"],
        0.8,
        Group::None,
    ),
    th("lightning", &["lightning", "shock*"], 0.8, Group::None),
    th("chaos", &["chaos", "poison*"], 0.8, Group::None),
    th("physical", &["physical", "bleed*"], 0.8, Group::None),
    th(
        "area of effect",
        &["area of effect", "area damage"],
        0.6,
        Group::None,
    ),
    th("accuracy", &["accuracy"], 0.4, Group::None),
    th("penetration", &["penetrat*"], 0.7, Group::None),
    th("ailments", &["ailment*"], 0.5, Group::None),
    th("bows", &["bow", "bows"], 1.0, Group::Weapon),
    th("crossbows", &["crossbow*"], 1.0, Group::Weapon),
    th("spears", &["spear*"], 1.0, Group::Weapon),
    th("maces", &["mace*"], 1.0, Group::Weapon),
    th(
        "quarterstaves",
        &["quarterstaff", "quarterstaves"],
        1.0,
        Group::Weapon,
    ),
    th("staves", &["staff", "staves"], 1.0, Group::Weapon),
    th("swords", &["sword*"], 1.0, Group::Weapon),
    th("axes", &["axe", "axes"], 1.0, Group::Weapon),
    th("flails", &["flail*"], 1.0, Group::Weapon),
    th("wands", &["wand*"], 1.0, Group::Weapon),
    th("sceptres", &["sceptre*"], 1.0, Group::Weapon),
    th("daggers", &["dagger*"], 1.0, Group::Weapon),
];

/// Defence themes: (name, words, weight). Kept separate from offence.
const DEFENCE: &[(&str, &[&str], f32)] = &[
    ("life", &["maximum life", "life regeneration"], 1.0),
    ("energy shield", &["energy shield"], 1.0),
    ("armour", &["armour"], 0.6),
    ("evasion", &["evasion"], 0.6),
    ("resistances", &["resistance*"], 0.8),
];

/// Defence share of allocated nodes above which no defence bonus is given.
const DEFENCE_TARGET_SHARE: f32 = 0.2;
/// Largest defence gain relative to a perfectly matching offence node.
const DEFENCE_WEIGHT: f32 = 0.3;
/// Themes need this many (notable-weighted) allocated nodes to count.
const MIN_EVIDENCE: f32 = 2.0;
/// A keyword in at most this many tree nodes is a "rare word" (skill names).
const RARE_DF: u32 = 12;

fn normalise(text: &str) -> String {
    let mut s = String::with_capacity(text.len() + 2);
    s.push(' ');
    for c in text.chars() {
        s.push(if c.is_alphanumeric() {
            c.to_ascii_lowercase()
        } else {
            ' '
        });
    }
    s.push(' ');
    s
}

fn pattern(w: &str) -> String {
    match w.strip_suffix('*') {
        Some(p) => format!(" {p}"),
        None => format!(" {w} "),
    }
}

fn patterns(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| pattern(w)).collect()
}

fn hit(padded: &str, pats: &[String]) -> bool {
    pats.iter().any(|p| padded.contains(p.as_str()))
}

/// A line that costs the player something (not just "reduced" enemy stats).
fn is_drawback(key: &str, value: Option<f64>) -> bool {
    let l = key.to_ascii_lowercase();
    const OK: &[&str] = &[
        "taken",
        "cost",
        "requirement",
        "penalty",
        "on you",
        "enemy",
        "enemies",
        "reservation",
        "charges used",
    ];
    if OK.iter().any(|w| l.contains(w)) {
        return false;
    }
    value.is_some_and(|v| v < 0.0)
        || l.contains("reduced")
        || l.contains(" less ")
        || l.contains("cannot")
        || l.starts_with("lose")
        || l.contains(" lose ")
}

const STOP: &[&str] = &[
    "with", "while", "chance", "when", "from", "your", "have", "that", "this", "than", "each",
    "per", "every", "grants", "gain", "gains",
];

/// Per node: signed theme hits, defence value, rare tokens.
struct NodeFeat {
    themes: Vec<i8>,
    defence: f32,
    /// (rare token id, sign)
    rare: Vec<(u32, i8)>,
}

pub struct HeuristicScorer {
    feats: Vec<NodeFeat>,
    rare_names: Vec<String>,
    // Profile, rebuilt by `begin`.
    weight: Vec<f32>,
    rare_weight: HashMap<u32, f32>,
    defence_need: f32,
}

impl HeuristicScorer {
    /// Parse every node once (a few ms on the full tree).
    pub fn new(tree: &PassiveTree) -> Self {
        let mut rare_ids: HashMap<String, u32> = HashMap::new();
        let mut df: HashMap<String, u32> = HashMap::new();
        let norm: Vec<Vec<(String, bool)>> = tree
            .nodes
            .iter()
            .map(|n| {
                n.stats
                    .iter()
                    .map(|line| {
                        let p = parse_stat(line);
                        let neg = is_drawback(&p.key, p.value);
                        (normalise(&p.key), neg)
                    })
                    .collect()
            })
            .collect();
        for lines in &norm {
            let mut seen: Vec<&str> = lines
                .iter()
                .flat_map(|(t, _)| t.split_whitespace())
                .collect();
            seen.sort_unstable();
            seen.dedup();
            for tok in seen {
                *df.entry(tok.to_owned()).or_default() += 1;
            }
        }
        let known = |tok: &str| {
            STOP.contains(&tok)
                || tok.len() < 4
                || !tok.chars().all(|c| c.is_ascii_alphabetic())
                || THEMES
                    .iter()
                    .flat_map(|t| t.words)
                    .chain(DEFENCE.iter().flat_map(|d| d.1))
                    .any(|w| {
                        let w = w.trim_end_matches('*');
                        w.split(' ').any(|p| tok.starts_with(p))
                    })
        };
        // Rare = in at most RARE_DF nodes and 1% of the tree (tiny test trees have no rare words).
        let rare_df = RARE_DF.min(tree.nodes.len() as u32 / 100);
        let mut rare_names = Vec::new();
        let theme_pats: Vec<Vec<String>> = THEMES.iter().map(|t| patterns(t.words)).collect();
        let def_pats: Vec<Vec<String>> = DEFENCE.iter().map(|d| patterns(d.1)).collect();
        let feats = norm
            .iter()
            .map(|lines| {
                let mut themes = vec![0i8; THEMES.len()];
                let mut defence = 0.0f32;
                let mut rare: Vec<(u32, i8)> = Vec::new();
                for (text, neg) in lines {
                    let sign = if *neg { -1 } else { 1 };
                    let mut def_line = false;
                    for (di, (_, _, w)) in DEFENCE.iter().enumerate() {
                        if !text.contains(" enemies ")
                            && !text.contains(" enemy ")
                            && hit(text, &def_pats[di])
                        {
                            defence += w * f32::from(sign);
                            def_line = true;
                        }
                    }
                    for (i, t) in THEMES.iter().enumerate() {
                        // "damage taken" lines are defence, not offence.
                        if (def_line || text.contains(" taken ")) && t.spec < 0.6 {
                            continue;
                        }
                        if hit(text, &theme_pats[i]) {
                            themes[i] = (themes[i] + sign).clamp(-1, 1);
                        }
                    }
                    for tok in text.split_whitespace() {
                        if df.get(tok).copied().unwrap_or(0) <= rare_df && !known(tok) {
                            let next = rare_ids.len() as u32;
                            let id = *rare_ids.entry(tok.to_owned()).or_insert_with(|| {
                                rare_names.push(tok.to_owned());
                                next
                            });
                            if !rare.iter().any(|r| r.0 == id) {
                                rare.push((id, sign));
                            }
                        }
                    }
                }
                NodeFeat {
                    themes,
                    defence: defence.clamp(-1.5, 1.5),
                    rare,
                }
            })
            .collect();
        Self {
            feats,
            rare_names,
            weight: vec![0.0; THEMES.len()],
            rare_weight: HashMap::new(),
            defence_need: 0.0,
        }
    }

    /// Value of one node under the current profile: (offence, per-theme
    /// contributions are added to `why`).
    fn node_value(&self, tree: &PassiveTree, n: NodeIdx, why: &mut [f32]) -> (f32, f32) {
        let f = &self.feats[n as usize];
        let kind = tree.node(n).kind();
        let mult = match kind {
            NodeKind::Notable => 2.0,
            NodeKind::Normal => 1.0,
            NodeKind::JewelSocket => 0.3,
            _ => 0.0,
        };
        let mut off = 0.0;
        for (i, t) in THEMES.iter().enumerate() {
            let s = f.themes[i];
            if s == 0 {
                continue;
            }
            let mut v = self.weight[i] * t.spec * f32::from(s);
            if s > 0 && t.group != Group::None {
                // Conflict: the build clearly leans on another member of an
                // exclusive group and not on this one.
                let lead = THEMES
                    .iter()
                    .enumerate()
                    .filter(|(_, o)| o.group == t.group)
                    .map(|(j, _)| self.weight[j])
                    .fold(0.0, f32::max);
                if self.weight[i] < 0.15 {
                    // A weapon-specific node is useless without that weapon,
                    // so it is a mismatch even before the build picks one.
                    if t.group == Group::Weapon {
                        v -= 0.5 * lead.max(1.0);
                    } else if lead >= 0.6 {
                        v -= 0.4 * lead;
                    }
                }
            }
            off += v;
            why[i] += v * mult;
        }
        for &(id, s) in &f.rare {
            if let Some(w) = self.rare_weight.get(&id) {
                off += 0.8 * w * f32::from(s);
            }
        }
        // Skipping a drawback-heavy notable is safer than pushing it.
        (
            off * mult,
            f.defence * if mult > 0.0 { mult.min(1.5) } else { 0.0 },
        )
    }
}

impl Scorer for HeuristicScorer {
    fn begin(&mut self, tree: &PassiveTree, alloc: &Allocation) -> Result<(), String> {
        let mut count = vec![0.0f32; THEMES.len()];
        let mut rare_count: HashMap<u32, f32> = HashMap::new();
        let (mut total, mut defended) = (0.0f32, 0.0f32);
        for a in alloc.iter() {
            let nd = tree.node(a);
            if nd.ascendancy.is_some() || !matches!(nd.kind(), NodeKind::Normal | NodeKind::Notable)
            {
                continue;
            }
            let w = if nd.flags.notable { 2.0 } else { 1.0 };
            total += w;
            let f = &self.feats[a as usize];
            for (i, &s) in f.themes.iter().enumerate() {
                if s > 0 {
                    count[i] += w;
                }
            }
            for &(id, s) in &f.rare {
                if s > 0 {
                    *rare_count.entry(id).or_default() += w;
                }
            }
            if f.defence > 0.0 {
                defended += w;
            }
        }
        // Normalise by the most-evidenced *specific* theme so generic words
        // ("damage") never set the scale.
        let top = THEMES
            .iter()
            .zip(&count)
            .filter(|(t, _)| t.spec >= 0.6)
            .map(|(_, &c)| c)
            .fold(0.0, f32::max);
        if top < MIN_EVIDENCE {
            return Err(
                "Allocate a few more nodes of your build first; suggestions follow their themes."
                    .into(),
            );
        }
        for (w, &c) in self.weight.iter_mut().zip(&count) {
            *w = if c >= MIN_EVIDENCE {
                (c / top).min(1.0)
            } else {
                0.0
            };
        }
        self.rare_weight = rare_count
            .into_iter()
            .filter(|&(_, c)| c >= MIN_EVIDENCE)
            .map(|(id, c)| (id, (c / top).min(1.0)))
            .collect();
        let share = if total > 0.0 { defended / total } else { 0.0 };
        self.defence_need = (1.0 - share / DEFENCE_TARGET_SHARE).clamp(0.0, 1.0);
        Ok(())
    }

    fn score(&self, tree: &PassiveTree, path: &[NodeIdx]) -> Option<Scored> {
        let mut why = vec![0.0f32; THEMES.len()];
        let (mut off, mut def) = (0.0, 0.0);
        for &n in path {
            let (o, d) = self.node_value(tree, n, &mut why);
            off += o;
            def += d;
        }
        let def_gain = def.max(0.0) * self.defence_need * DEFENCE_WEIGHT;
        let gain = off + def_gain;
        // Only recommend if offence fits on its own, or defence is really
        // missing; a net-negative path (drawbacks) never is.
        if off < 0.0 || gain <= 0.0 {
            return None;
        }
        let mut order: Vec<usize> = (0..THEMES.len()).filter(|&i| why[i] > 0.05).collect();
        order.sort_by(|&a, &b| why[b].total_cmp(&why[a]));
        // Skip the generic themes in the wording when something specific exists.
        let specific: Vec<usize> = order
            .iter()
            .copied()
            .filter(|&i| THEMES[i].spec >= 0.5)
            .collect();
        let names: Vec<&str> = if specific.is_empty() {
            &order
        } else {
            &specific
        }
        .iter()
        .take(2)
        .map(|&i| THEMES[i].name)
        .collect();
        let mut reasons = Vec::new();
        if !names.is_empty() {
            reasons.push(format!("matches {}", names.join(" + ")));
        } else if def_gain > 0.0 {
            reasons.push("adds defence your build is light on".to_owned());
        } else if off > 0.0 {
            let rare = path
                .iter()
                .flat_map(|&n| &self.feats[n as usize].rare)
                .filter(|r| self.rare_weight.contains_key(&r.0))
                .map(|r| self.rare_names[r.0 as usize].as_str())
                .next();
            reasons.push(format!("matches {}", rare.unwrap_or("your build")));
        }
        if def_gain > 0.0 && off > 0.0 && def_gain > 0.25 * gain {
            reasons.push("(+ some defence)".to_owned());
        }
        // Mention a notable picked up along the way.
        if let Some(&via) = path[..path.len() - 1]
            .iter()
            .find(|&&n| tree.node(n).flags.notable)
        {
            reasons.push(format!("via {}", tree.node(via).name));
        }
        Some(Scored { gain, reasons })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tree_data::{Connection, NodeFlags, NodeId, RawGroup, RawNode, RawTree};

    /// A chain from the start with side branches:
    ///
    /// ```text
    /// 1(start)-2-3-4-5-6          (2..4 allocated, projectile / attack speed)
    ///          |   |  |
    ///          7   8  9-10        7: projectile, 8: mace, 9: life, 10: projectile notable (2 away from 4)
    /// ```
    fn tree() -> PassiveTree {
        let edges: &[(NodeId, NodeId)] = &[
            (1, 2),
            (2, 3),
            (3, 4),
            (4, 5),
            (5, 6),
            (2, 7),
            (3, 8),
            (4, 9),
            (9, 10),
        ];
        let stats: &[(NodeId, &[&str])] = &[
            (2, &["10% increased Projectile Damage"]),
            (
                3,
                &[
                    "8% increased Attack Speed",
                    "10% increased Projectile Damage",
                ],
            ),
            (4, &["12% increased Projectile Damage"]),
            (5, &["10% increased Mace Damage"]),
            (6, &["5% increased Cold Damage"]),
            (7, &["12% increased Projectile Damage"]),
            (8, &["20% increased Mace Damage"]),
            (9, &["+10 to maximum Life"]),
            (
                10,
                &[
                    "15% increased Projectile Damage",
                    "6% increased Attack Speed",
                ],
            ),
        ];
        let nodes = (1..=10)
            .map(|id| RawNode {
                id,
                name: format!("n{id}"),
                group: Some(1),
                stats: stats
                    .iter()
                    .find(|s| s.0 == id)
                    .map(|s| s.1.iter().map(|x| (*x).to_owned()).collect())
                    .unwrap_or_default(),
                connections: edges
                    .iter()
                    .filter(|e| e.0 == id)
                    .map(|e| Connection::to(e.1))
                    .collect(),
                flags: NodeFlags {
                    class_start: if id == 1 { vec![0] } else { vec![] },
                    notable: id == 10,
                    ..Default::default()
                },
                ..Default::default()
            })
            .collect();
        PassiveTree::build(RawTree {
            groups: vec![RawGroup {
                id: 1,
                ..Default::default()
            }],
            nodes,
            ..Default::default()
        })
    }

    #[test]
    fn projectile_build_gets_projectile_suggestions() {
        let t = tree();
        let i = |id| t.idx_of(id).unwrap();
        let mut a = Allocation::new(&t, i(1));
        a.try_allocate(&t, i(4)).unwrap(); // 2, 3, 4
        let mut scorer = HeuristicScorer::new(&t);
        let s = suggest(&t, &a, &mut scorer, 3);
        let ids: Vec<NodeId> = s.items.iter().map(|x| t.node(x.node).id).collect();
        assert!(!ids.is_empty(), "{s:?}");
        // The projectile notable 2 away and the projectile node 1 away fit best; every pick is
        // reachable (path starts next to the allocation) and none is the
        // mace / cold branch.
        assert!(ids[..2].contains(&10) && ids[..2].contains(&7), "{s:?}");
        for x in &s.items {
            assert!(a.path_to(&t, x.node).is_some());
            assert_eq!(x.path.len(), x.cost as usize);
            assert!(x.reason.contains("point"), "{}", x.reason);
        }
        assert!(!ids.contains(&5) && !ids.contains(&8), "{ids:?}");
        assert!(
            s.items[0].reason.contains("projectile"),
            "{}",
            s.items[0].reason
        );
    }

    #[test]
    fn empty_build_has_no_basis() {
        let t = tree();
        let a = Allocation::new(&t, t.idx_of(1).unwrap());
        let s = suggest(&t, &a, &mut HeuristicScorer::new(&t), 3);
        assert!(s.items.is_empty() && s.note.is_some());
    }
}
