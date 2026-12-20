//! Suggestions on GGG's real tree (skipped if not cloned): sanity + timing.

use std::path::PathBuf;
use std::time::Instant;

use planner_core::Allocation;
use planner_core::suggest::{HeuristicScorer, suggest};
use tree_data::{GggExportSource, NodeIdx, PassiveTree};

fn real_tree() -> Option<PassiveTree> {
    let dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/upstream/poe2-skilltree-export");
    dir.join("data.json")
        .exists()
        .then(|| tree_data::load(&GggExportSource { dir }).unwrap())
}

/// Allocate the nearest node whose text contains `word`, `n` times.
fn grow(t: &PassiveTree, a: &mut Allocation, word: &str, n: usize) {
    for _ in 0..n {
        let best = (0..t.nodes.len() as NodeIdx)
            .filter(|&i| {
                let nd = t.node(i);
                !a.is_allocated(i)
                    && nd.ascendancy.is_none()
                    && !nd.flags.keystone
                    && nd.stats.iter().any(|s| s.to_lowercase().contains(word))
            })
            .filter_map(|i| Some((a.path_to(t, i)?.len(), i)))
            .min();
        let Some((_, i)) = best else { return };
        a.try_allocate(t, i).unwrap();
    }
}

#[test]
fn real_tree_suggestions() {
    let Some(t) = real_tree() else { return };
    for (class, word) in [
        ("Ranger", "projectile"),
        ("Warrior", "mace"),
        ("Witch", "minion"),
    ] {
        let c = t.classes.iter().position(|c| c.name == class).unwrap() as u32;
        let mut a = Allocation::for_class(&t, c).unwrap();
        grow(&t, &mut a, word, 6);
        let mut scorer = HeuristicScorer::new(&t);
        let t0 = Instant::now();
        let s = suggest(&t, &a, &mut scorer, 5);
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        eprintln!(
            "== {class} / {word}: {} allocated, recompute {ms:.2} ms",
            a.len()
        );
        for x in &s.items {
            eprintln!(
                "  {} [{}]: {} -> {:?}",
                t.node(x.node).name,
                x.cost,
                x.reason,
                t.node(x.node).stats
            );
            assert!(a.path_to(&t, x.node).is_some());
        }
        eprintln!("  note: {:?}", s.note);
        let t0 = Instant::now();
        let _ = HeuristicScorer::new(&t);
        eprintln!(
            "  scorer build {:.2} ms",
            t0.elapsed().as_secs_f64() * 1000.0
        );
        assert!(!s.items.is_empty());
    }
}
