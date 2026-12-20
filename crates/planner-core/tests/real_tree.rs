//! End-to-end check against GGG's real export, if it is cloned locally
//! (`data/upstream/poe2-skilltree-export`). Skipped otherwise.

use std::path::PathBuf;

use planner_core::Allocation;
use tree_data::{EdgeShape, GggExportSource, NodeIdx, PassiveTree};

fn real_tree() -> Option<PassiveTree> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/upstream/poe2-skilltree-export");
    if !dir.join("data.json").exists() {
        eprintln!("skipping: {} not found", dir.display());
        return None;
    }
    Some(tree_data::load(&GggExportSource { dir }).expect("real tree loads"))
}

#[test]
fn real_tree_loads_and_paths() {
    let Some(tree) = real_tree() else { return };
    assert!(tree.nodes.len() > 5000, "{} nodes", tree.nodes.len());
    assert!(tree.warnings.is_empty(), "{:?}", &tree.warnings[..tree.warnings.len().min(10)]);
    assert!(tree.edges.iter().any(|e| matches!(e.shape, EdgeShape::Arc { .. })));

    // Every playable class has a start, and starts are shared in pairs.
    let starts = tree.class_starts();
    assert!(starts.len() >= 10, "{starts:?}");

    // Monk (Shadow/Monk start) can reach a keystone, and the path follows edges.
    let monk = tree.classes.iter().position(|c| c.name == "Monk").expect("Monk class") as u32;
    let start = tree.class_start(monk).expect("Monk start");
    let mut alloc = Allocation::new(&tree, start);
    let keystone = (0..tree.nodes.len() as NodeIdx)
        .filter(|&n| tree.node(n).flags.keystone)
        .min_by(|&a, &b| {
            let d = |n: NodeIdx| tree.node(n).pos.dist(tree.node(start).pos);
            d(a).total_cmp(&d(b))
        })
        .unwrap();
    let path = alloc.allocate_path(&tree, keystone).expect("nearest keystone reachable");
    assert!(!path.is_empty() && path.len() < 40, "{} nodes", path.len());
    for w in path.windows(2) {
        assert!(tree.neighbors(w[0]).contains(&w[1]));
    }
    assert!(path.iter().all(|&n| !tree.node(n).flags.mastery && tree.node(n).ascendancy.is_none()));

    // Picking an ascendancy opens only that ascendancy.
    let asc = &tree.classes[monk as usize].ascendancies[0].id;
    alloc.set_ascendancy(&tree, Some(asc));
    let inside = (0..tree.nodes.len() as NodeIdx)
        .find(|&n| tree.node(n).ascendancy.as_deref() == Some(asc.as_str()) && !tree.node(n).flags.ascendancy_start)
        .unwrap();
    assert!(alloc.path_to(&tree, inside).is_some());
    let other = (0..tree.nodes.len() as NodeIdx)
        .find(|&n| tree.node(n).ascendancy.as_deref().is_some_and(|a| a != asc))
        .unwrap();
    assert!(alloc.path_to(&tree, other).is_none());
    assert!(alloc.is_connected(&tree));
}
