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
//!   A line counts by its size (40% is four typical 10% lines), and not at all
//!   when it needs something the build doesn't use (a totem, another element).
//!   It only says a node fits, never that it is strongest.
//!   `examples/suggest_report.rs` prints its picks for realistic builds and
//!   checks them against the calc engine.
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
    let mut order = Vec::new();
    while let Some(cur) = queue.pop_front() {
        let d = dist[cur as usize];
        if d > 0 {
            order.push(cur);
        }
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
    // Worth of the route to each node; outward, so a route's prefix is known.
    let mut worth = vec![0.0f32; n];
    for t in order {
        let d = dist[t as usize];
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
        worth[t as usize] = s.gain;
        // The target itself must be worth its point, not ride on good nodes
        // on the way (those are suggested on their own).
        let own = s.gain - worth[prev[t as usize] as usize];
        if s.gain <= 0.0 || own < 0.5 * s.gain / f32::from(d) || !eligible_target(tree, t) {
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
    let floor = ranked.first().map_or(0.0, |b| b.per_point * 0.1);
    for cand in ranked {
        if cand.per_point < floor {
            break;
        }
        if out.items.len() == limit {
            break;
        }
        // One suggestion per route: skip nodes on, or beyond, a picked path,
        // and routes that are mostly the same as a picked one.
        let overlaps = out.items.iter().any(|p| {
            let shared = cand.path.iter().filter(|n| p.path.contains(n)).count();
            p.path.contains(&cand.node)
                || cand.path.contains(&p.node)
                || shared * 2 > cand.path.len()
        });
        // Small nodes of one kind ("Melee Damage") come in dozens: show the
        // best one, so the list offers different choices.
        let nd = tree.node(cand.node);
        let repeat = !nd.flags.notable
            && out.items.iter().any(|p| {
                let o = tree.node(p.node);
                !o.flags.notable && o.name == nd.name
            });
        if !overlaps && !repeat {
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
    /// Damage element: another element's nodes do nothing for the build.
    Element,
    /// Something the build must do for the line to work at all (summon a
    /// totem, parry, wield two weapons). Unused mechanic = the line is worth
    /// nothing.
    Mechanic,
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
    th("minions", &["minion*", "spectre*"], 1.0, Group::Delivery),
    th("attacks", &["attack*"], 0.5, Group::None),
    th("damage", &["damage"], 0.2, Group::None),
    th(
        "attack speed",
        &["attack speed", "attack and cast speed"],
        0.9,
        Group::None,
    ),
    th("cast speed", &["cast speed"], 0.9, Group::None),
    th("skill speed", &["skill speed"], 0.9, Group::None),
    th("critical hits", &["critical*"], 0.9, Group::None),
    th("fire", &["fire", "ignite*", "burn*"], 0.8, Group::Element),
    th(
        "cold",
        &["cold", "freeze*", "chill*", "frozen"],
        0.8,
        Group::Element,
    ),
    th("lightning", &["lightning", "shock*"], 0.8, Group::Element),
    th("elemental damage", &["elemental"], 0.8, Group::None),
    th("chaos", &["chaos"], 0.8, Group::Element),
    th("poison", &["poison*"], 0.9, Group::Mechanic),
    th("physical", &["physical"], 0.8, Group::None),
    th("bleeding", &["bleed*"], 0.9, Group::Mechanic),
    th("stun", &["stun buildup", "stunned"], 0.6, Group::None),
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
    th("two-handed weapons", &["two handed"], 0.9, Group::Mechanic),
    th("one-handed weapons", &["one handed"], 0.9, Group::Mechanic),
    th("dual wielding", &["dual wielding"], 0.9, Group::Mechanic),
    th("companions", &["companion*"], 1.0, Group::Mechanic),
    th("totems", &["totem*"], 1.0, Group::Mechanic),
    th("shapeshifting", &["shapeshift*"], 1.0, Group::Mechanic),
    th(
        "warcries",
        &["warcry", "warcries", "warcried"],
        0.9,
        Group::Mechanic,
    ),
    th("rage", &["rage"], 0.8, Group::Mechanic),
    th("parrying", &["parry*", "parried"], 0.9, Group::Mechanic),
    th("blocking", &["block*"], 0.6, Group::Mechanic),
    th(
        "shields",
        &["shield skills", "equipped shield"],
        0.8,
        Group::Mechanic,
    ),
    th("grenades", &["grenade*"], 0.9, Group::Mechanic),
    th("traps", &["trap", "traps", "hazard*"], 0.9, Group::Mechanic),
    th(
        "curses",
        &["curse", "curses", "cursed"],
        0.8,
        Group::Mechanic,
    ),
    th("marks", &["mark", "marks", "marked"], 0.8, Group::Mechanic),
    th("heralds", &["herald*"], 0.8, Group::Mechanic),
    th("offerings", &["offering*"], 0.8, Group::Mechanic),
    th("banners", &["banner*"], 0.8, Group::Mechanic),
    th("elemental infusions", &["infusion*"], 0.8, Group::Mechanic),
    th("frenzy charges", &["frenzy charge*"], 0.8, Group::Mechanic),
    th("power charges", &["power charge*"], 0.8, Group::Mechanic),
    th(
        "endurance charges",
        &["endurance charge*"],
        0.8,
        Group::Mechanic,
    ),
];

/// What a theme says about another: (evidence, implied theme, share). Every
/// spell build gains from cast speed even before it has taken any.
const IMPLIED: &[(&str, &str, f32)] = &[
    ("spell damage", "cast speed", 0.6),
    ("melee damage", "attacks", 0.7),
    ("bows", "attacks", 0.7),
    ("attacks", "attack speed", 0.6),
    ("attack speed", "skill speed", 1.0),
    ("cast speed", "skill speed", 1.0),
    ("fire", "elemental damage", 0.9),
    ("cold", "elemental damage", 0.9),
    ("lightning", "elemental damage", 0.9),
    ("elemental damage", "penetration", 0.6),
];

/// Share a line with a condition ("if you've been hit recently") keeps, unless
/// the build is known to meet it.
const CONDITIONAL: f32 = 0.7;

/// Defence themes: (name, words, weight). Kept separate from offence.
const DEFENCE: &[(&str, &[&str], f32); 5] = &[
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
/// Largest line size counted as missing defence: it is a nudge, not a goal.
const MAX_MISSING_SIZE: f32 = 2.0;
/// Extra worth of a defence the build already invests in (an energy shield
/// build wants energy shield nodes, whatever its offence share).
const DEFENCE_AFFINITY: f32 = 0.5;
/// The defence types builds specialise in (indices into [`DEFENCE`]).
const DEFENCE_TYPES: std::ops::Range<usize> = 1..4;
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

/// Split "effect if / while / against condition" into effect and condition.
/// Only the effect is a benefit; the condition is something the build must do.
fn split_condition(text: &str) -> (&str, &str) {
    const MARKS: &[&str] = &[
        " if ",
        " while ",
        " when ",
        " recently ",
        " against ",
        " within ",
        " further ",
        " until ",
    ];
    let at = MARKS.iter().filter_map(|m| text.find(m)).min();
    // Both halves keep their padding space for word matching.
    at.map_or((text, ""), |i| (&text[..=i], &text[i..]))
}

/// A line about the player's defence or recovery, not their offence, although
/// it may name an element ("+8% to Cold Resistance", "Freeze Duration on you").
fn is_protective(text: &str) -> bool {
    [" taken ", " on you ", " threshold "]
        .iter()
        .any(|w| text.contains(w))
}

/// One stat line, reduced to what scoring needs.
#[derive(Clone)]
struct LineFeat {
    /// Signed size: 1.0 = a typical small node's line of this kind, so 40%
    /// counts four times as much as 10%.
    size: f32,
    /// [`THEMES`] the effect matches (indices).
    themes: Vec<u8>,
    conditional: bool,
    /// Themes named by the condition that the build must have.
    needs: Vec<u8>,
    /// Matched [`DEFENCE`] entries (indices).
    defence: Vec<u8>,
    /// Rare token ids.
    rare: Vec<u32>,
}

/// Largest size of one line, so a single odd number can't take over.
const MAX_SIZE: f32 = 4.0;

pub struct HeuristicScorer {
    feats: Vec<Vec<LineFeat>>,
    rare_names: Vec<String>,
    // Profile, rebuilt by `begin`.
    weight: Vec<f32>,
    rare_weight: HashMap<u32, f32>,
    defence_need: f32,
    /// Investment per [`DEFENCE`] entry, 0..=1.
    defence_weight: [f32; DEFENCE.len()],
    leads: Leads,
}

/// Contribution of a path, and why.
struct Value {
    offence: f32,
    defence: f32,
    themes: Vec<f32>,
    by_defence: [f32; DEFENCE.len()],
}

impl HeuristicScorer {
    /// Parse every node once (a few ms on the full tree).
    pub fn new(tree: &PassiveTree) -> Self {
        struct Line {
            text: String,
            key: String,
            value: Option<f64>,
            drawback: bool,
        }
        let norm: Vec<Vec<Line>> = tree
            .nodes
            .iter()
            .map(|n| {
                n.stats
                    .iter()
                    .map(|line| {
                        let p = parse_stat(line);
                        Line {
                            text: normalise(&p.key),
                            drawback: is_drawback(&p.key, p.value),
                            key: p.key,
                            value: p.value,
                        }
                    })
                    .collect()
            })
            .collect();

        // How many nodes use a word, and the typical (median) value of each
        // line template on small nodes: the yardstick for `LineFeat::size`.
        let mut df: HashMap<&str, u32> = HashMap::new();
        let mut small: HashMap<&str, Vec<f64>> = HashMap::new();
        for (lines, node) in norm.iter().zip(&tree.nodes) {
            let mut seen: Vec<&str> = lines
                .iter()
                .flat_map(|l| l.text.split_whitespace())
                .collect();
            seen.sort_unstable();
            seen.dedup();
            for tok in seen {
                *df.entry(tok).or_default() += 1;
            }
            if node.kind() == NodeKind::Normal && node.ascendancy.is_none() {
                for l in lines {
                    if let Some(v) = l.value {
                        small.entry(&l.key).or_default().push(v.abs());
                    }
                }
            }
        }
        let typical: HashMap<&str, f64> = small
            .into_iter()
            .map(|(k, mut v)| {
                v.sort_by(f64::total_cmp);
                (k, v[v.len() / 2])
            })
            .collect();
        let size = |l: &Line, notable: bool| {
            let reference = typical.get(l.key.as_str()).copied().or_else(|| {
                // "increased damage" of some kind: 10% is a small node.
                (l.text.contains(" increased ") && l.text.contains(" damage ")).then_some(10.0)
            });
            let raw = match (l.value, reference) {
                (Some(v), Some(r)) if r > 0.0 => (v.abs() / r) as f32,
                _ if notable => 2.0,
                _ => 1.0,
            };
            raw.clamp(0.3, MAX_SIZE) * if l.drawback { -1.0 } else { 1.0 }
        };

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
        let mut rare_ids: HashMap<&str, u32> = HashMap::new();
        for (&tok, &n) in &df {
            if n <= rare_df && !known(tok) {
                rare_ids.insert(tok, 0);
            }
        }
        let mut rare_names: Vec<String> = rare_ids.keys().map(|t| (*t).to_owned()).collect();
        rare_names.sort_unstable();
        for (i, name) in rare_names.iter().enumerate() {
            *rare_ids.get_mut(name.as_str()).expect("just listed") = i as u32;
        }

        let theme_pats: Vec<Vec<String>> = THEMES.iter().map(|t| patterns(t.words)).collect();
        let def_pats: Vec<Vec<String>> = DEFENCE.iter().map(|d| patterns(d.1)).collect();
        // Everything but the size depends on the template alone, and the same
        // templates come back on many nodes.
        let classify = |text: &str| -> LineFeat {
            // Stats of minions and companions are not the player's.
            let theirs = text.starts_with(" minion") || text.starts_with(" companion");
            let defence: Vec<u8> = if theirs
                || text.contains(" enemies ")
                || text.contains(" enemy ")
                || text.contains(" penetrat")
                || text.contains(" break ")
            {
                Vec::new()
            } else {
                (0..DEFENCE.len())
                    .filter(|&i| hit(split_condition(text).0, &def_pats[i]))
                    .map(|i| i as u8)
                    .collect()
            };
            let (effect, condition) = split_condition(text);
            let protective = !defence.is_empty() || is_protective(text);
            let themes = THEMES
                .iter()
                .enumerate()
                .filter(|(i, t)| {
                    let offence_only = t.group != Group::Mechanic;
                    let minions = t.words[0] == "minion*";
                    !(offence_only && (protective || (theirs && !minions)))
                        && hit(effect, &theme_pats[*i])
                })
                .map(|(i, _)| i as u8)
                .collect();
            let needs = THEMES
                .iter()
                .enumerate()
                .filter(|(i, t)| t.group != Group::None && hit(condition, &theme_pats[*i]))
                .map(|(i, _)| i as u8)
                .collect();
            let mut rare: Vec<u32> = text
                .split_whitespace()
                .filter_map(|tok| rare_ids.get(tok).copied())
                .collect();
            rare.sort_unstable();
            rare.dedup();
            LineFeat {
                size: 0.0,
                themes,
                conditional: !condition.is_empty(),
                needs,
                defence,
                rare,
            }
        };
        let mut seen: HashMap<&str, LineFeat> = HashMap::new();
        let feats = norm
            .iter()
            .zip(&tree.nodes)
            .map(|(lines, node)| {
                lines
                    .iter()
                    .map(|l| LineFeat {
                        size: size(l, node.flags.notable),
                        ..seen
                            .entry(&l.key)
                            .or_insert_with(|| classify(&l.text))
                            .clone()
                    })
                    .collect()
            })
            .collect();
        Self {
            feats,
            rare_names,
            weight: vec![0.0; THEMES.len()],
            rare_weight: HashMap::new(),
            defence_need: 0.0,
            defence_weight: [0.0; DEFENCE.len()],
            leads: Leads::default(),
        }
    }

    /// Add one node's worth under the current profile.
    fn add_node(&self, n: NodeIdx, out: &mut Value) {
        let leads = &self.leads;
        let mut missing = 0.0f32;
        for line in &self.feats[n as usize] {
            let mut size = line.size;
            if size > 0.0 {
                let mechanic = |i: &&u8| THEMES[**i as usize].group == Group::Mechanic;
                let mut elements = line
                    .themes
                    .iter()
                    .filter(|&&i| THEMES[i as usize].group == Group::Element)
                    .peekable();
                // Needs something the build shows no sign of, or is all about
                // elements it doesn't use.
                let unused = line
                    .themes
                    .iter()
                    .filter(mechanic)
                    .chain(&line.needs)
                    .any(|&i| self.weight[i as usize] == 0.0)
                    || (leads.element >= 0.3
                        && elements.peek().is_some()
                        && elements.all(|&i| self.weight[i as usize] < 0.15));
                if unused {
                    continue;
                }
                if let Some(&i) = line.needs.iter().find(mechanic) {
                    // "While you have a totem", for a totem build.
                    let i = i as usize;
                    let v = 0.5 * self.weight[i] * THEMES[i].spec * size;
                    out.offence += v;
                    out.themes[i] += v;
                } else if line.conditional {
                    size *= CONDITIONAL;
                }
            }
            for &i in &line.themes {
                let i = i as usize;
                let t = &THEMES[i];
                let mut v = self.weight[i] * t.spec * size;
                if size > 0.0 && self.weight[i] < 0.15 {
                    // Conflict: the build clearly leans on another member of
                    // an exclusive group and not on this one.
                    if t.group == Group::Weapon {
                        // A weapon-specific node is useless without that
                        // weapon, so it is a mismatch even before the build
                        // picks one.
                        v -= 0.5 * leads.weapon.max(1.0) * size;
                    } else if t.group == Group::Delivery && leads.delivery >= 0.6 {
                        v -= 0.4 * leads.delivery * size;
                    }
                }
                out.offence += v;
                out.themes[i] += v;
            }
            for id in &line.rare {
                if let Some(w) = self.rare_weight.get(id) {
                    out.offence += 0.8 * w * size;
                }
            }
            for &d in &line.defence {
                let d = d as usize;
                let size = DEFENCE[d].2 * size;
                let v = DEFENCE_AFFINITY * self.defence_weight[d] * size;
                out.defence += v;
                out.by_defence[d] += v;
                // Missing defence counts, but not in a type the build ignores
                // (evasion for an armour build).
                let fits = !DEFENCE_TYPES.contains(&d)
                    || self.defence_weight[d] > 0.0
                    || self.defence_weight[DEFENCE_TYPES].iter().all(|&w| w == 0.0);
                if fits {
                    missing = missing.max(size.min(MAX_MISSING_SIZE));
                }
            }
        }
        out.defence += missing * self.defence_need * DEFENCE_WEIGHT;
    }

    fn find_leads(&self) -> Leads {
        let lead = |g: Group| {
            THEMES
                .iter()
                .zip(&self.weight)
                .filter(|(t, _)| t.group == g)
                .map(|(_, &w)| w)
                .fold(0.0, f32::max)
        };
        Leads {
            delivery: lead(Group::Delivery),
            weapon: lead(Group::Weapon),
            element: lead(Group::Element),
        }
    }
}

/// Strongest theme of each exclusive group in the current profile.
#[derive(Default)]
struct Leads {
    delivery: f32,
    weapon: f32,
    element: f32,
}

impl Scorer for HeuristicScorer {
    fn begin(&mut self, tree: &PassiveTree, alloc: &Allocation) -> Result<(), String> {
        let mut count = vec![0.0f32; THEMES.len()];
        let mut def_count = [0.0f32; DEFENCE.len()];
        let mut rare_count: HashMap<u32, f32> = HashMap::new();
        let (mut total, mut defended) = (0.0f32, 0.0f32);
        let (mut themes, mut rare) = (Vec::new(), Vec::new());
        for a in alloc.iter() {
            let nd = tree.node(a);
            if nd.ascendancy.is_some() || !matches!(nd.kind(), NodeKind::Normal | NodeKind::Notable)
            {
                continue;
            }
            let w = if nd.flags.notable { 2.0 } else { 1.0 };
            total += w;
            themes.clear();
            rare.clear();
            let mut def = [false; DEFENCE.len()];
            for line in self.feats[a as usize].iter().filter(|l| l.size > 0.0) {
                themes.extend_from_slice(&line.themes);
                rare.extend_from_slice(&line.rare);
                for &d in &line.defence {
                    def[d as usize] = true;
                }
            }
            // Evidence counts nodes, not lines.
            themes.sort_unstable();
            themes.dedup();
            rare.sort_unstable();
            rare.dedup();
            for &i in &themes {
                count[i as usize] += w;
            }
            for &id in &rare {
                *rare_count.entry(id).or_default() += w;
            }
            for (c, _) in def_count.iter_mut().zip(def).filter(|(_, d)| *d) {
                *c += w;
            }
            if def.contains(&true) {
                defended += w;
            }
        }
        // Normalise by the most-evidenced *specific* theme so generic words
        // ("damage") never set the scale. A build that has only picked its
        // defences so far is a basis too.
        let offence = THEMES
            .iter()
            .zip(&count)
            .filter(|(t, _)| t.spec >= 0.6)
            .map(|(_, &c)| c)
            .fold(0.0, f32::max);
        let defence = def_count.iter().copied().fold(0.0, f32::max);
        let top = if offence >= MIN_EVIDENCE {
            offence
        } else {
            defence
        };
        if top < MIN_EVIDENCE {
            return Err(
                "Allocate a few more nodes of your build first; suggestions follow their themes."
                    .into(),
            );
        }
        let share_of = |c: f32| {
            if c >= MIN_EVIDENCE {
                (c / top).min(1.0)
            } else {
                0.0
            }
        };
        for (w, &c) in self.weight.iter_mut().zip(&count) {
            *w = share_of(c);
        }
        self.defence_weight = def_count.map(share_of);
        // Leads come from evidence alone, before implied themes.
        self.leads = self.find_leads();
        let at = |name: &str| THEMES.iter().position(|t| t.name == name).expect("theme");
        for &(from, to, share) in IMPLIED {
            let (from, to) = (at(from), at(to));
            self.weight[to] = self.weight[to].max(share * self.weight[from]);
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
        let mut value = Value {
            offence: 0.0,
            defence: 0.0,
            themes: vec![0.0; THEMES.len()],
            by_defence: [0.0; DEFENCE.len()],
        };
        for &n in path {
            self.add_node(n, &mut value);
        }
        let (off, why) = (value.offence, &value.themes);
        let def_gain = value.defence.max(0.0);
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
            // Name the defence when the build already leans on it.
            let (best, _) = value
                .by_defence
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .expect("defences");
            reasons.push(if self.defence_weight[best] > 0.3 {
                format!("matches {}", DEFENCE[best].0)
            } else {
                "adds defence your build is light on".to_owned()
            });
        } else if off > 0.0 {
            let rare = path
                .iter()
                .flat_map(|&n| &self.feats[n as usize])
                .flat_map(|l| &l.rare)
                .filter(|r| self.rare_weight.contains_key(r))
                .map(|&r| self.rare_names[r as usize].as_str())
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
        build(10, edges, stats, &[10])
    }

    fn build(
        n: NodeId,
        edges: &[(NodeId, NodeId)],
        stats: &[(NodeId, &[&str])],
        notables: &[NodeId],
    ) -> PassiveTree {
        let nodes = (1..=n)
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
                    notable: notables.contains(&id),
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

    /// A lightning spell build (2, 3) with every other node one point away.
    #[test]
    fn size_element_and_mechanic_decide() {
        let edges: Vec<(NodeId, NodeId)> = (2..=9)
            .map(|id| (if id == 2 { 1 } else { 2 }, id))
            .collect();
        let t = build(
            9,
            &edges,
            &[
                (
                    2,
                    &[
                        "10% increased Spell Damage",
                        "10% increased Lightning Damage",
                    ],
                ),
                (
                    3,
                    &[
                        "10% increased Spell Damage",
                        "10% increased Lightning Damage",
                    ],
                ),
                (4, &["10% increased Spell Damage"]),
                (5, &["30% increased Spell Damage"]),
                (6, &["Damage Penetrates 15% Fire Resistance"]),
                (7, &["Damage Penetrates 15% Lightning Resistance"]),
                (
                    8,
                    &["Spells deal 40% increased Damage while you have a Totem"],
                ),
                (9, &["+8% to Lightning Resistance"]),
            ],
            &[5, 6, 7, 8],
        );
        let i = |id| t.idx_of(id).unwrap();
        let mut a = Allocation::new(&t, i(1));
        a.try_allocate(&t, i(3)).unwrap();
        let s = suggest(&t, &a, &mut HeuristicScorer::new(&t), 9);
        let find = |id| s.items.iter().position(|x| x.node == i(id));
        assert_eq!(find(5), Some(0), "30% beats 10%: {s:?}");
        assert!(find(4).is_some() && find(7).is_some(), "{s:?}");
        assert_eq!(find(6), None, "fire is useless here: {s:?}");
        assert_eq!(find(8), None, "no totem in this build: {s:?}");
        if let Some(p) = find(9) {
            assert!(!s.items[p].reason.contains("lightning"), "{s:?}");
        }
    }

    #[test]
    fn empty_build_has_no_basis() {
        let t = tree();
        let a = Allocation::new(&t, t.idx_of(1).unwrap());
        let s = suggest(&t, &a, &mut HeuristicScorer::new(&t), 3);
        assert!(s.items.is_empty() && s.note.is_some());
    }
}
