//! Compare the engine with headless Path of Building on the reference builds, check node power where
//! PoB's node power was exported, and time recomputes.
//!
//!     cargo run -p calc --release --example compare
//!
//! Needs the exported data (`tools/pob-oracle/README.md`).

use std::path::Path;
use std::time::Instant;

use calc::reference::{COMPARED, check_node_power, diff_pct, load_references};
use calc::{Config, GameData, calculate, calculate_with, find_export_dir, prepare};

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir =
        find_export_dir(&root).expect("no data/pob-export found (see tools/pob-oracle/README.md)");
    let t = Instant::now();
    let data = GameData::load(&dir).expect("load data");
    println!(
        "data loaded from {} in {:.0} ms",
        dir.display(),
        t.elapsed().as_secs_f64() * 1e3
    );
    let refs = load_references(
        &root.join("tools/pob-oracle/builds"),
        &dir.join("oracle.jsonl"),
    )
    .expect("references");
    let config = Config::default();
    let mut worst = 0.0f64;
    for r in &refs {
        let ch = r.character();
        let prepared = match prepare(&data, &ch) {
            Ok(p) => p,
            Err(e) => {
                println!("\n{}: cannot prepare: {e}", r.spec.name);
                continue;
            }
        };
        let out = calculate(&data, &prepared, &config);
        println!("\n{} ({})", r.spec.name, r.oracle.skill);
        println!(
            "  {:<16} {:>14} {:>14} {:>9}",
            "output", "PoB", "Ariadne", "diff %"
        );
        for k in COMPARED {
            let Some(&pob) = r.oracle.outputs.get(*k) else {
                continue;
            };
            let ours = out.get(k);
            let d = diff_pct(ours, pob);
            worst = worst.max(d);
            let mark = if d > 0.5 { "  <-- off" } else { "" };
            println!("  {k:<16} {pob:>14.4} {ours:>14.4} {d:>9.4}{mark}");
        }
        if !out.unsupported.is_empty() {
            println!("  unsupported: {}", out.unsupported.join("; "));
        }
        if !out.unread.is_empty() {
            println!("  not read by the engine: {}", out.unread.join(", "));
        }

        let power_file = dir.join("power").join(format!("{}.jsonl", r.spec.name));
        if let Some(p) = check_node_power(&data, &prepared, &config, &power_file) {
            println!(
                "  node power vs PoB: {}/{} nodes within 0.5%; {} off but flagged as not modelled; {} off silently",
                p.matched,
                p.total,
                p.flagged,
                p.silent.len()
            );
            for (kind, (n, good)) in &p.by_kind {
                println!("    {kind:<12} {good}/{n}");
            }
            let mut reasons: Vec<_> = p.reasons.iter().collect();
            reasons.sort_by(|a, b| b.1.cmp(a.1));
            let top: Vec<String> = reasons
                .iter()
                .take(12)
                .map(|(r, n)| format!("{r} x{n}"))
                .collect();
            println!("    flagged because: {}", top.join("; "));
            for m in p.silent.iter().take(10) {
                let name = data
                    .nodes
                    .get(&m.node)
                    .map(|n| n.name.as_str())
                    .unwrap_or("?");
                println!(
                    "    SILENT {} {name}: {:.2}% ({})",
                    m.node, m.diff_pct, m.what
                );
            }
        }

        // Timing: a full recompute (modifier database + defence + offence) from the prepared build.
        // Best of several batches, so other load on the machine skews it less.
        let mut sink = 0.0;
        let mut full = f64::MAX;
        for _ in 0..5 {
            let iters = 400;
            let t = Instant::now();
            for _ in 0..iters {
                sink += calculate(&data, &prepared, &config).get("TotalDPS");
            }
            full = full.min(t.elapsed().as_secs_f64() / iters as f64);
        }
        // Node power: recompute once per candidate node.
        let candidates: Vec<u32> = data
            .nodes
            .keys()
            .copied()
            .filter(|id| !ch.nodes.contains(id))
            .take(300)
            .collect();
        let t = Instant::now();
        for id in &candidates {
            sink += calculate_with(&data, &prepared, &config, &[*id]).get("TotalDPS");
        }
        let power = t.elapsed().as_secs_f64();
        std::hint::black_box(sink);
        println!(
            "  recompute: {:.1} µs; node power over {} candidate nodes: {:.2} ms",
            full * 1e6,
            candidates.len(),
            power * 1e3
        );
    }
    println!("\nworst difference: {worst:.4}% over {} builds", refs.len());
}
