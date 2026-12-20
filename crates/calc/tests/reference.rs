//! The engine against headless Path of Building on the reference builds (`tools/pob-oracle/builds`).
//!
//! Needs the exported data in `data/pob-export` (or `ARIADNE_POB_EXPORT`); see `tools/pob-oracle/README.md`.
//! Without it the test prints why and passes, since the data is game-derived and never committed.

use std::path::Path;

use calc::reference::{COMPARED, check_node_power, diff_pct, load_references};
use calc::{Config, GameData, calculate, find_export_dir, prepare};

#[test]
fn reference_builds_match_pob() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let Some(dir) = find_export_dir(&root) else {
        eprintln!("skipped: no data/pob-export (see tools/pob-oracle/README.md)");
        return;
    };
    let data = GameData::load(&dir).expect("load data");
    let refs = load_references(
        &root.join("tools/pob-oracle/builds"),
        &dir.join("oracle.jsonl"),
    )
    .expect("references");
    assert!(!refs.is_empty(), "no oracle results in {}", dir.display());
    let config = Config::default();
    let mut failures = Vec::new();
    for r in &refs {
        let prepared =
            prepare(&data, &r.character()).unwrap_or_else(|e| panic!("{}: {e}", r.spec.name));
        let out = calculate(&data, &prepared, &config);
        for k in COMPARED {
            let Some(&pob) = r.oracle.outputs.get(*k) else {
                continue;
            };
            let d = diff_pct(out.get(k), pob);
            if d > 0.5 {
                failures.push(format!(
                    "{} {k}: PoB {pob}, ours {} ({d:.3}%)",
                    r.spec.name,
                    out.get(k)
                ));
            }
        }
        // Node power: a node may be flagged as not modelled, but never silently wrong.
        let power_file = dir.join("power").join(format!("{}.jsonl", r.spec.name));
        if let Some(p) = check_node_power(&data, &prepared, &config, &power_file) {
            for m in &p.silent {
                failures.push(format!(
                    "{} node {} silently off by {:.2}% ({})",
                    r.spec.name, m.node, m.diff_pct, m.what
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "differences from PoB above 0.5%:\n{}",
        failures.join("\n")
    );
}
