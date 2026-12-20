//! End-to-end checks of the allocation rules against GGG's real export, if it
//! is cloned locally (`data/upstream/poe2-skilltree-export`). Skipped otherwise.

use std::path::PathBuf;

use planner_core::{AllocError, AllocMode, Allocation, PointBudget, PointKind};
use tree_data::{EdgeShape, GggExportSource, NodeIdx, PassiveTree};

fn real_tree() -> Option<PassiveTree> {
    let dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/upstream/poe2-skilltree-export");
    if !dir.join("data.json").exists() {
        eprintln!("skipping: {} not found", dir.display());
        return None;
    }
    Some(tree_data::load(&GggExportSource { dir }).expect("real tree loads"))
}

fn class(tree: &PassiveTree, name: &str) -> u32 {
    tree.classes
        .iter()
        .position(|c| c.name == name)
        .unwrap_or_else(|| panic!("class {name}")) as u32
}

fn idx(tree: &PassiveTree, id: u32) -> NodeIdx {
    tree.idx_of(id).unwrap_or_else(|| panic!("node {id}"))
}

/// Reachable nodes matching `pred`, nearest (by path length) first.
fn by_distance(
    tree: &PassiveTree,
    a: &Allocation,
    pred: impl Fn(NodeIdx) -> bool,
) -> Vec<(usize, NodeIdx)> {
    let mut v: Vec<_> = (0..tree.nodes.len() as NodeIdx)
        .filter(|&n| !a.is_allocated(n) && pred(n))
        .filter_map(|n| Some((a.path_to(tree, n)?.len(), n)))
        .collect();
    v.sort_unstable();
    v
}

#[test]
fn real_tree_loads_and_paths() {
    let Some(tree) = real_tree() else { return };
    assert!(tree.nodes.len() > 5000, "{} nodes", tree.nodes.len());
    assert!(
        tree.warnings.is_empty(),
        "{:?}",
        &tree.warnings[..tree.warnings.len().min(10)]
    );
    assert!(
        tree.edges
            .iter()
            .any(|e| matches!(e.shape, EdgeShape::Arc { .. }))
    );
    assert!(tree.class_starts().len() >= 10);
    assert_eq!(
        tree.classes[class(&tree, "Monk") as usize].base_attributes,
        [7, 11, 11]
    );

    // Shared starts carry per-class overrides (Witch has 23 pairs).
    let witch = Allocation::for_class(&tree, class(&tree, "Witch")).unwrap();
    let overridden = (0..tree.nodes.len() as NodeIdx)
        .filter(|&n| witch.node_override(&tree, n).is_some())
        .count();
    assert_eq!(overridden, 23);
}

#[test]
fn budget_enforcement() {
    let Some(tree) = real_tree() else { return };
    let mut a = Allocation::for_class(&tree, class(&tree, "Monk")).unwrap();
    a.set_budget(PointBudget {
        passive: 5,
        ..PointBudget::default()
    });

    let keystones = by_distance(&tree, &a, |n| tree.node(n).flags.keystone);
    let (len, far) = keystones[0];
    assert!(len > 5);
    assert_eq!(
        a.try_allocate(&tree, far),
        Err(AllocError::OverBudget(PointKind::Passive))
    );
    assert_eq!(a.len(), 1, "a refused allocation changes nothing");
    let near = by_distance(&tree, &a, |_| true)
        .into_iter()
        .find(|&(l, _)| l == 5)
        .unwrap()
        .1;
    a.try_allocate(&tree, near).unwrap();
    assert_eq!(a.points(&tree).passive_spent, 5);
    let next = by_distance(&tree, &a, |_| true)[0].1;
    assert_eq!(
        a.try_allocate(&tree, next),
        Err(AllocError::OverBudget(PointKind::Passive))
    );

    // Ascendancy: 8 points, separate from the passive pool.
    assert!(a.set_ascendancy(&tree, Some("Monk3")));
    let mut refused = false;
    for _ in 0..20 {
        let Some(&(_, n)) = by_distance(&tree, &a, |n| tree.node(n).ascendancy.is_some()).first()
        else {
            break;
        };
        match a.try_allocate(&tree, n) {
            Ok(_) => {}
            Err(e) => {
                assert_eq!(e, AllocError::OverBudget(PointKind::Ascendancy));
                refused = true;
                break;
            }
        }
    }
    let p = a.points(&tree);
    assert!(refused);
    assert!(p.ascendancy_spent <= 8 && p.ascendancy_spent >= 7, "{p:?}");
    assert_eq!(
        p.passive_spent, 5,
        "ascendancy points do not use passive points"
    );

    // Weapon-set pool: per set, also capped by the budget.
    a.set_budget(PointBudget {
        passive: 100,
        weapon_set: 2,
        ..PointBudget::default()
    });
    assert!(a.set_mode(AllocMode::WeaponSet(1)));
    let three = by_distance(&tree, &a, |_| true)
        .into_iter()
        .find(|&(l, _)| l == 3)
        .unwrap()
        .1;
    assert_eq!(
        a.try_allocate(&tree, three),
        Err(AllocError::OverBudget(PointKind::WeaponSet(1)))
    );

    // Node grants: Oracle "Passive Point" adds a passive point.
    let mut d = Allocation::for_class(&tree, class(&tree, "Druid")).unwrap();
    d.set_ascendancy(&tree, Some("Druid1"));
    let before = d.points(&tree).passive_max;
    d.try_allocate(&tree, idx(&tree, 11335)).unwrap();
    assert_eq!(d.points(&tree).passive_max, before + 1);
}

#[test]
fn ascendancy_isolation() {
    let Some(tree) = real_tree() else { return };
    let monk = class(&tree, "Monk");
    let mut a = Allocation::for_class(&tree, monk).unwrap();
    let main = by_distance(&tree, &a, |n| tree.node(n).flags.keystone)[0].1;
    let path = a.allocate_path(&tree, main).unwrap();
    assert!(path.iter().all(|&n| tree.node(n).ascendancy.is_none()));

    let is_asc = |id: &str, n: NodeIdx| tree.node(n).ascendancy.as_deref() == Some(id);
    let inside = (0..tree.nodes.len() as NodeIdx)
        .find(|&n| is_asc("Monk3", n) && !tree.node(n).flags.ascendancy_start)
        .unwrap();
    assert!(
        a.path_to(&tree, inside).is_none(),
        "no ascendancy picked yet"
    );
    assert!(a.set_ascendancy(&tree, Some("Monk3")));
    let asc_path = a.allocate_path(&tree, inside).unwrap();
    assert!(
        asc_path.iter().all(|&n| is_asc("Monk3", n)),
        "ascendancy paths stay inside it"
    );
    let other = (0..tree.nodes.len() as NodeIdx)
        .find(|&n| is_asc("Monk1", n))
        .unwrap();
    assert!(a.path_to(&tree, other).is_none());
    a.set_mode(AllocMode::WeaponSet(1));
    let reachable = by_distance(&tree, &a, |_| true);
    assert!(
        reachable
            .iter()
            .all(|&(_, n)| tree.node(n).ascendancy.is_none()),
        "weapon sets never reach ascendancy nodes"
    );
    a.set_mode(AllocMode::Global);
    assert!(a.is_connected(&tree));

    // Shadow shares Monk's start: picking a Shadow ascendancy switches class
    // and keeps the main tree, dropping the Monk ascendancy.
    let kept = a.len() - asc_path.len() - 1;
    assert!(a.set_ascendancy(&tree, Some("Shadow1")));
    assert_eq!(a.class(), class(&tree, "Shadow"));
    assert!(a.is_allocated(main) && !a.is_allocated(inside));
    assert_eq!(a.len(), kept + 1);

    // A class elsewhere starts over.
    assert!(a.set_ascendancy(&tree, Some("Witch1")));
    assert_eq!(a.class(), class(&tree, "Witch"));
    assert_eq!(a.start(), tree.class_start(class(&tree, "Witch")).unwrap());
    assert_eq!(a.len(), 2, "class start + ascendancy start");
}

#[test]
fn weapon_sets_keep_global_nodes_global() {
    let Some(tree) = real_tree() else { return };
    let mut a = Allocation::for_class(&tree, class(&tree, "Warrior")).unwrap();
    let global_only = |n: NodeIdx| tree.node(n).flags.keystone || tree.node(n).flags.jewel_socket;
    let target = by_distance(&tree, &a, global_only)[0].1;

    assert!(a.set_mode(AllocMode::WeaponSet(1)));
    assert!(
        a.path_to(&tree, target).is_none(),
        "keystones and sockets are global only"
    );
    let small = by_distance(&tree, &a, |n| !global_only(n))
        .into_iter()
        .find(|&(l, _)| l == 3)
        .unwrap()
        .1;
    let set_nodes = a.allocate_path(&tree, small).unwrap();
    assert!(
        set_nodes
            .iter()
            .all(|&n| !a.is_global(n) && a.weapon_sets_of(n).eq([1]))
    );
    assert!(a.set_mode(AllocMode::WeaponSet(2)));
    assert!(!a.is_active(small), "set 1 nodes are not active in set 2");

    // Allocating globally through weapon-set nodes makes them global.
    a.set_mode(AllocMode::Global);
    let path = a.allocate_path(&tree, target).unwrap();
    assert!(path.iter().all(|&n| a.is_global(n)));
    assert!(a.is_connected(&tree));
}

#[test]
fn refund_cascade_with_sets_and_unlocks() {
    let Some(tree) = real_tree() else { return };
    let mut a = Allocation::for_class(&tree, class(&tree, "Druid")).unwrap();
    a.set_budget(PointBudget {
        passive: 1000,
        ..PointBudget::default()
    });

    // Oracle "The Unseen Path" (5571) unlocks the shapeshifting nodes.
    let unseen = idx(&tree, 5571);
    let locked = (0..tree.nodes.len() as NodeIdx)
        .filter(|&n| tree.node(n).unlock == [unseen])
        .min_by_key(|&n| a.path_to(&tree, n).map_or(usize::MAX, |p| p.len()))
        .unwrap();
    assert!(
        a.path_to(&tree, locked).is_none(),
        "locked until 5571 is allocated"
    );
    a.set_ascendancy(&tree, Some("Druid1"));
    a.allocate_path(&tree, unseen).unwrap();
    let main_path = a.allocate_path(&tree, locked).expect("unlocked");

    // Weapon-set nodes hanging off the unlocked node.
    a.set_mode(AllocMode::WeaponSet(1));
    let beyond = tree
        .neighbors(locked)
        .iter()
        .copied()
        .find(|&n| a.is_pathable(&tree, n))
        .unwrap();
    a.allocate_path(&tree, beyond).unwrap();
    a.set_mode(AllocMode::Global);

    let removed = a.refund_cascade(&tree, unseen);
    assert_eq!(removed[0], unseen);
    assert!(removed.contains(&locked) && removed.contains(&beyond));
    assert!(!a.is_allocated(locked) && !a.is_allocated(beyond));
    // The path up to the first locked node does not depend on 5571.
    let free_prefix = main_path
        .iter()
        .take_while(|&&n| tree.node(n).unlock.is_empty());
    assert!(free_prefix.clone().count() > 0 && free_prefix.into_iter().all(|&n| a.is_allocated(n)));
    assert!(a.is_connected(&tree));
}
