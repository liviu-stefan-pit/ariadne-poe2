//! Worst-case timing of `path_to` / `refund_set` on GGG's real tree.
//!
//! `cargo run --release -p planner-core --example path_timing`

use std::path::PathBuf;
use std::time::Instant;

use planner_core::{AllocMode, Allocation, PointBudget};
use tree_data::{GggExportSource, NodeIdx, PassiveTree};

fn time<T>(label: &str, iters: u32, mut f: impl FnMut() -> T) {
    for _ in 0..10 {
        std::hint::black_box(f());
    }
    let mut samples: Vec<f64> = (0..iters)
        .map(|_| {
            let t = Instant::now();
            std::hint::black_box(f());
            t.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    samples.sort_by(f64::total_cmp);
    let avg = samples.iter().sum::<f64>() / samples.len() as f64;
    let p99 = samples[samples.len() * 99 / 100];
    let max = samples[samples.len() - 1];
    println!("{label:<44} avg {avg:>6.1} us   p99 {p99:>6.1} us   max {max:>6.1} us");
}

/// Reachable node with the longest path (the BFS has to explore the most).
fn farthest(tree: &PassiveTree, a: &Allocation) -> NodeIdx {
    (0..tree.nodes.len() as NodeIdx)
        .filter_map(|n| Some((a.path_to(tree, n)?.len(), n)))
        .max()
        .unwrap()
        .1
}

fn main() {
    let dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/upstream/poe2-skilltree-export");
    let tree =
        tree_data::load(&GggExportSource { dir }).expect("real tree (clone the GGG export first)");
    println!("{} nodes", tree.nodes.len());
    let monk = tree.classes.iter().position(|c| c.name == "Monk").unwrap() as u32;

    let mut a = Allocation::for_class(&tree, monk).unwrap();
    a.set_budget(PointBudget {
        passive: 10_000,
        weapon_set: 10_000,
        ..PointBudget::default()
    });
    a.set_ascendancy(&tree, Some("Monk3"));
    let far = farthest(&tree, &a);
    println!(
        "fresh tree: farthest path {} nodes",
        a.path_to(&tree, far).unwrap().len()
    );
    time("path_to farthest, fresh tree", 2000, || {
        a.path_to(&tree, far)
    });

    // A full build: ~120 global points spread over the tree, plus weapon sets.
    let keystones: Vec<NodeIdx> = (0..tree.nodes.len() as NodeIdx)
        .filter(|&n| tree.node(n).flags.keystone)
        .collect();
    for &k in &keystones {
        if a.points(&tree).passive_spent >= 110 {
            break;
        }
        let _ = a.try_allocate(&tree, k);
    }
    a.set_mode(AllocMode::WeaponSet(1));
    for _ in 0..12 {
        let n = farthest(&tree, &a);
        let p = a.path_to(&tree, n).unwrap();
        a.allocate_path(&tree, p[0]);
    }
    a.set_mode(AllocMode::Global);
    println!(
        "built: {} nodes allocated, points {:?}",
        a.len(),
        a.points(&tree)
    );

    let far = farthest(&tree, &a);
    time("path_to farthest, full build, global", 2000, || {
        a.path_to(&tree, far)
    });
    a.set_mode(AllocMode::WeaponSet(2));
    let far2 = farthest(&tree, &a);
    time("path_to farthest, full build, weapon set 2", 2000, || {
        a.path_to(&tree, far2)
    });
    a.set_mode(AllocMode::Global);
    let asc = (0..tree.nodes.len() as NodeIdx)
        .filter(|&n| tree.node(n).ascendancy.as_deref() == Some("Monk3"))
        .filter_map(|n| Some((a.path_to(&tree, n)?.len(), n)))
        .max()
        .unwrap()
        .1;
    time("path_to farthest ascendancy node", 2000, || {
        a.path_to(&tree, asc)
    });
    let unreachable = (0..tree.nodes.len() as NodeIdx)
        .find(|&n| !a.is_allocated(n) && a.path_to(&tree, n).is_none())
        .unwrap();
    time("path_to unreachable node", 2000, || {
        a.path_to(&tree, unreachable)
    });
    let first = a
        .iter()
        .find(|&n| n != a.start() && !tree.node(n).flags.ascendancy_start)
        .unwrap();
    time("refund_set near the start (big cascade)", 2000, || {
        a.refund_set(&tree, first)
    });
}
