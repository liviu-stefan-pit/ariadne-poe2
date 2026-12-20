//! What do the node suggestions say for a set of realistic builds, and how long do they take?
//!
//!     cargo run --release -p planner-core --example suggest_report [-- filter]
//!
//! `-- sweep` instead grows 60 random builds and prints only the average real DPS of the suggestions, to
//! compare two versions of the scorer on builds nobody tuned it for.
//!
//! Needs GGG's tree export: `$ARIADNE_TREE_DIR`, else `data/upstream/poe2-skilltree-export`.
//!
//! When the calc engine's data is there too (`$ARIADNE_POB_EXPORT` or `data/pob-export`), builds with
//! a skill and gear also show the real DPS change of every suggested path, next to what a scorer built
//! on the calc engine would have picked. That is the yardstick for the heuristic.

use std::path::{Path, PathBuf};
use std::time::Instant;

use calc::{Character, Config, GameData, Prepared, calculate, calculate_with, prepare};
use planner_core::Allocation;
use planner_core::suggest::{HeuristicScorer, Scored, Scorer, Suggestion, suggest};
use tree_data::{GggExportSource, NodeIdx, PassiveTree};

const SHOWN: usize = 6;

struct Build {
    name: &'static str,
    class: &'static str,
    /// Notables to path to, in order (nearest node with that name).
    notables: &'static [&'static str],
    /// Reference build in `tools/pob-oracle/builds` whose skill and gear are used for real DPS.
    gear: Option<&'static str>,
}

const BUILDS: &[Build] = &[
    Build {
        name: "bow Ranger (lightning arrow)",
        class: "Ranger",
        notables: &[
            "Honed Instincts",
            "Clean Shot",
            "Careful Aim",
            "Precision Salvo",
            "Death from Afar",
        ],
        gear: Some("ranger-la-gear"),
    },
    Build {
        name: "spell Sorceress (spark)",
        class: "Sorceress",
        notables: &[
            "Raw Power",
            "Practiced Signs",
            "Elemental Force",
            "Essence of the Storm",
            "Breath of Lightning",
        ],
        gear: Some("sorc-spark-gear"),
    },
    Build {
        name: "melee Warrior (two-handed mace)",
        class: "Warrior",
        notables: &["Brutal", "Smash", "Devastation", "Singular Purpose"],
        gear: Some("warrior-boneshatter"),
    },
    Build {
        name: "minion Witch",
        class: "Witch",
        notables: &[
            "Emboldening Lead",
            "Gravedigger",
            "Deadly Swarm",
            "Necrotised Flesh",
            "Restless Dead",
        ],
        gear: None,
    },
    Build {
        name: "totem Warrior",
        class: "Warrior",
        notables: &[
            "Brutal",
            "Tasalio's Torrent",
            "Valako's Tempest",
            "Ancestral Artifice",
            "Ancestral Alacrity",
        ],
        gear: None,
    },
    Build {
        name: "poison Ranger",
        class: "Ranger",
        notables: &["Lasting Toxins", "Low Tolerance", "Stacking Toxins"],
        gear: None,
    },
    Build {
        name: "critical-hit Sorceress",
        class: "Sorceress",
        notables: &["Raw Power", "Critical Overload", "Sudden Escalation"],
        gear: Some("sorc-spark-gear"),
    },
    Build {
        name: "energy shield Sorceress",
        class: "Sorceress",
        notables: &[
            "Pure Energy",
            "Rapid Recharge",
            "Dampening Shield",
            "Melding",
        ],
        gear: None,
    },
    Build {
        name: "early Ranger",
        class: "Ranger",
        notables: &["Honed Instincts"],
        gear: Some("ranger-la-gear"),
    },
    Build {
        name: "early Sorceress",
        class: "Sorceress",
        notables: &["Raw Power"],
        gear: Some("sorc-spark-gear"),
    },
    Build {
        name: "early Warrior",
        class: "Warrior",
        notables: &["Brutal"],
        gear: Some("warrior-boneshatter"),
    },
];

/// Stage 2 sketch: a path is worth the DPS it adds, in percent.
struct CalcScorer<'a> {
    data: &'a GameData,
    prepared: Prepared,
    config: Config,
    base: f64,
}

impl CalcScorer<'_> {
    fn dps_gain(&self, tree: &PassiveTree, path: &[NodeIdx]) -> f64 {
        let ids: Vec<u32> = path.iter().map(|&n| tree.node(n).id).collect();
        let out = calculate_with(self.data, &self.prepared, &self.config, &ids);
        (out.get("TotalDPS") / self.base - 1.0) * 100.0
    }
}

impl Scorer for CalcScorer<'_> {
    fn begin(&mut self, _: &PassiveTree, _: &Allocation) -> Result<(), String> {
        Ok(())
    }
    fn score(&self, tree: &PassiveTree, path: &[NodeIdx]) -> Option<Scored> {
        let gain = self.dps_gain(tree, path) as f32;
        (gain > 0.0).then(|| Scored {
            gain,
            reasons: vec![format!("{gain:+.1}% DPS")],
        })
    }
}

fn calc_scorer<'a>(
    data: &'a GameData,
    tree: &PassiveTree,
    alloc: &Allocation,
    class: &str,
    gear: &str,
) -> CalcScorer<'a> {
    #[derive(serde::Deserialize)]
    struct Spec {
        level: u32,
        items: Vec<String>,
        skills: Vec<String>,
    }
    let file = root().join(format!("tools/pob-oracle/builds/{gear}.json"));
    let spec: Spec = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let ch = Character {
        class: class.into(),
        level: spec.level,
        nodes: alloc.iter().map(|n| tree.node(n).id).collect(),
        items: spec.items,
        skill: spec.skills[0].clone(),
    };
    let prepared = prepare(data, &ch).unwrap();
    let config = Config::default();
    let base = calculate(data, &prepared, &config).get("TotalDPS");
    CalcScorer {
        data,
        prepared,
        config,
        base,
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn allocate(tree: &PassiveTree, b: &Build) -> Allocation {
    let class = tree.classes.iter().position(|c| c.name == b.class).unwrap();
    let mut a = Allocation::for_class(tree, class as u32).unwrap();
    for name in b.notables {
        let (_, target) = (0..tree.nodes.len() as NodeIdx)
            .filter(|&i| tree.node(i).name == *name && tree.node(i).flags.notable)
            .filter_map(|i| Some((a.path_to(tree, i)?.len(), i)))
            .min()
            .unwrap_or_else(|| panic!("no notable {name}"));
        a.try_allocate(tree, target).unwrap();
    }
    a
}

fn print(tree: &PassiveTree, items: &[Suggestion], truth: Option<&CalcScorer>) {
    for s in items {
        let n = tree.node(s.node);
        let kind = if n.flags.notable { "*" } else { " " };
        let dps = truth.map_or(String::new(), |t| {
            format!(" [{:+.1}% DPS]", t.dps_gain(tree, &s.path))
        });
        println!(
            "  {kind} {} ({} pt, {:.2}/pt) {}{dps}\n        {}",
            n.name,
            s.cost,
            s.per_point,
            s.reason,
            n.stats.join("; ")
        );
    }
}

/// Mean real DPS gain per point over a list.
fn dps_per_point(tree: &PassiveTree, items: &[Suggestion], truth: &CalcScorer) -> f64 {
    let sum: f64 = items
        .iter()
        .map(|s| truth.dps_gain(tree, &s.path) / f64::from(s.cost))
        .sum();
    sum / items.len().max(1) as f64
}

/// Grow a build the way a player might: again and again one of the better damage notables nearby, picked
/// at random. Uses only the calc engine, so it is the same whatever the heuristic says.
fn random_build(
    tree: &PassiveTree,
    data: &GameData,
    class: &str,
    gear: &str,
    seed: u64,
) -> Allocation {
    let mut rng = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let ci = tree.classes.iter().position(|c| c.name == class).unwrap();
    let mut a = Allocation::for_class(tree, ci as u32).unwrap();
    let steps = 1 + seed % 6;
    for _ in 0..steps {
        let truth = calc_scorer(data, tree, &a, class, gear);
        let mut near: Vec<(f64, NodeIdx)> = (0..tree.nodes.len() as NodeIdx)
            .filter(|&i| tree.node(i).flags.notable && tree.node(i).ascendancy.is_none())
            .filter(|&i| !a.is_allocated(i))
            .filter_map(|i| Some((i, a.path_to(tree, i)?)))
            .filter(|(_, p)| p.len() <= 8)
            .map(|(i, p)| (truth.dps_gain(tree, &p) / p.len() as f64, i))
            .filter(|x| x.0 > 0.0)
            .collect();
        near.sort_by(|x, y| y.0.total_cmp(&x.0).then(x.1.cmp(&y.1)));
        near.truncate(12);
        if near.is_empty() {
            break;
        }
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        a.try_allocate(tree, near[(rng % near.len() as u64) as usize].1)
            .unwrap();
    }
    a
}

fn sweep(tree: &PassiveTree, data: &GameData) {
    let mut scorer = HeuristicScorer::new(tree);
    for (class, gear) in [
        ("Ranger", "ranger-la-gear"),
        ("Sorceress", "sorc-spark-gear"),
        ("Warrior", "warrior-boneshatter"),
    ] {
        let (mut all, mut first, mut useless, mut shown, mut kinds) = (0.0, 0.0, 0, 0, 0);
        const N: u64 = 20;
        for seed in 1..=N {
            let a = random_build(tree, data, class, gear, seed);
            let truth = calc_scorer(data, tree, &a, class, gear);
            let s = suggest(tree, &a, &mut scorer, SHOWN).items;
            all += dps_per_point(tree, &s, &truth);
            first += dps_per_point(tree, &s[..s.len().min(1)], &truth);
            shown += s.len();
            useless += s
                .iter()
                .filter(|x| truth.dps_gain(tree, &x.path) <= 0.01)
                .count();
            let mut names: Vec<&str> = s.iter().map(|x| tree.node(x.node).name.as_str()).collect();
            names.sort_unstable();
            names.dedup();
            kinds += names.len();
        }
        println!(
            "{class:<10} real DPS per point: top pick {:.2}%, list average {:.2}%; {shown} shown, {kinds} different, {useless} add no DPS",
            first / N as f64,
            all / N as f64
        );
    }
}

fn main() {
    let filter = std::env::args().nth(1).unwrap_or_default();
    let dir = std::env::var_os("ARIADNE_TREE_DIR").map_or_else(
        || root().join("data/upstream/poe2-skilltree-export"),
        PathBuf::from,
    );
    let tree = tree_data::load(&GggExportSource { dir }).expect("tree export");
    let data = calc::find_export_dir(&root()).and_then(|d| GameData::load(&d).ok());

    if filter == "sweep" {
        sweep(
            &tree,
            &data.expect("the sweep needs the calc engine's data"),
        );
        return;
    }

    let t0 = Instant::now();
    let mut scorer = HeuristicScorer::new(&tree);
    println!("scorer build {:.1} ms", t0.elapsed().as_secs_f64() * 1e3);

    for b in BUILDS.iter().filter(|b| b.name.contains(&filter)) {
        let a = allocate(&tree, b);
        let mut times: Vec<f64> = (0..50)
            .map(|_| {
                let t0 = Instant::now();
                std::hint::black_box(suggest(&tree, &a, &mut scorer, SHOWN));
                t0.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        times.sort_by(f64::total_cmp);
        let s = suggest(&tree, &a, &mut scorer, SHOWN);
        println!(
            "\n== {} | {} points | recompute median {:.2} ms, worst {:.2} ms",
            b.name,
            a.points(&tree).passive_spent,
            times[times.len() / 2],
            times[times.len() - 1],
        );
        if let Some(note) = &s.note {
            println!("  note: {note}");
        }
        let truth = data
            .as_ref()
            .zip(b.gear)
            .map(|(d, g)| calc_scorer(d, &tree, &a, b.class, g));
        print(&tree, &s.items, truth.as_ref());
        if let Some(mut truth) = truth {
            let t0 = Instant::now();
            let best = suggest(&tree, &a, &mut truth, SHOWN);
            let ms = t0.elapsed().as_secs_f64() * 1e3;
            println!(
                "  -- calc engine picks ({ms:.0} ms); mean DPS per point: heuristic {:.2}%, calc {:.2}%",
                dps_per_point(&tree, &s.items, &truth),
                dps_per_point(&tree, &best.items, &truth),
            );
            print(&tree, &best.items, None);
        }
    }
}
