//! `tree-compiler`: build-time tool that turns each tag of GGG's
//! `poe2-skilltree-export` repo into a validated, versioned local tree pack.
//!
//! Output (never committed, derived from unlicensed data): `<out>/<version>/`
//! with `tree.pack` (postcard), `tree.json` (debug), `changelog.md`, plus
//! `<out>/manifest.json`.

mod diff;
mod validate;

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tree_data::RawTree;

/// Contents of `tree.pack`: a postcard-encoded [`Pack`].
#[derive(Serialize, Deserialize)]
struct Pack {
    format: u32,
    version: String,
    source_tag: String,
    source_commit: String,
    tree: RawTree,
}

#[derive(Serialize)]
struct ManifestEntry {
    version: String,
    source_tag: String,
    source_commit: String,
    source_sha256: String,
    pack_sha256: String,
    json_sha256: String,
    nodes: usize,
    groups: usize,
    warnings: usize,
}

const PACK_FORMAT: u32 = 1;
/// Release order; `--all` processes these and diffs each against the previous.
const TAGS: &[&str] = &["0.4.0", "0.5.0", "0.5.1", "0.5.2", "0.5.5", "1.0.0"];

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn git(repo: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .output()
        .map_err(|e| format!("git: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out.stdout)
}

fn usage() -> ! {
    eprintln!(
        "usage: tree-compiler [--all | --tag <tag>] [--out data/packs] [--upstream data/upstream/poe2-skilltree-export]"
    );
    std::process::exit(2)
}

fn main() {
    let mut tags: Vec<String> = Vec::new();
    let mut out = PathBuf::from("data/packs");
    let mut upstream = PathBuf::from("data/upstream/poe2-skilltree-export");
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--all" => tags = TAGS.iter().map(|s| s.to_string()).collect(),
            "--tag" => tags.push(args.next().unwrap_or_else(|| usage())),
            "--out" => out = args.next().unwrap_or_else(|| usage()).into(),
            "--upstream" => upstream = args.next().unwrap_or_else(|| usage()).into(),
            _ => usage(),
        }
    }
    if tags.is_empty() {
        tags = TAGS.iter().map(|s| s.to_string()).collect();
    }
    if let Err(e) = run(&tags, &out, &upstream) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

struct Loaded {
    raw: RawTree,
    json: serde_json::Value,
    commit: String,
    sha256: String,
}

fn load_tag(upstream: &Path, tag: &str) -> Result<Loaded, String> {
    let bytes = git(upstream, &["show", &format!("{tag}:data.json")])?;
    let commit = String::from_utf8_lossy(&git(
        upstream,
        &["rev-parse", &format!("{tag}^{{commit}}")],
    )?)
    .trim()
    .to_string();
    let mut raw = tree_data::ggg::parse(&bytes).map_err(|e| format!("{tag}: {e:?}"))?;
    raw.version = tag.to_string();
    let json = serde_json::from_slice(&bytes).map_err(|e| format!("{tag}: {e}"))?;
    Ok(Loaded {
        raw,
        json,
        commit,
        sha256: sha(&bytes),
    })
}

fn run(tags: &[String], out: &Path, upstream: &Path) -> Result<(), String> {
    if !upstream.join(".git").exists() {
        return Err(format!(
            "{} is not a git clone; run: git clone https://github.com/grindinggear/poe2-skilltree-export.git {}",
            upstream.display(),
            upstream.display()
        ));
    }
    // Always diff against the release before, even for a single --tag.
    let mut prev: Option<(String, Loaded)> = None;
    let mut entries = Vec::new();
    for tag in tags {
        let pos = TAGS.iter().position(|t| t == tag);
        if let (Some(i), None) = (pos, &prev)
            && i > 0
        {
            let p = TAGS[i - 1];
            prev = Some((p.to_string(), load_tag(upstream, p)?));
        }
        let cur = load_tag(upstream, tag)?;
        let mut warnings = Vec::new();

        let pos_issues = validate::check_positions(&cur.raw, validate::POS_TOLERANCE);
        if let Some(worst) = pos_issues
            .iter()
            .max_by(|a, b| a.distance.total_cmp(&b.distance))
        {
            warnings.push(format!(
                "{} nodes more than {} units off orbit math (worst: node {} by {:.1})",
                pos_issues.len(),
                validate::POS_TOLERANCE,
                worst.id,
                worst.distance
            ));
        }
        let dangling = validate::dangling_edges(&cur.raw);
        if !dangling.is_empty() {
            warnings.push(format!(
                "{} dangling edges, e.g. {:?}",
                dangling.len(),
                &dangling[..dangling.len().min(3)]
            ));
        }
        for (k, n) in validate::unknown_fields(&cur.json) {
            warnings.push(format!("unknown field {k} ({n}x)"));
        }
        let built = tree_data::PassiveTree::build(cur.raw.clone());
        if !built.warnings.is_empty() {
            warnings.push(format!(
                "{} build warnings, e.g. {}",
                built.warnings.len(),
                built.warnings[0]
            ));
        }

        let dir = out.join(tag);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut changelog = None;
        if let Some((ptag, p)) = &prev {
            let (m0, m1) = (validate::meta(&p.json), validate::meta(&cur.json));
            if m0 != m1 {
                warnings.push(format!("meta changed vs {ptag}: {m0:?} -> {m1:?}"));
            }
            if p.raw.constants != cur.raw.constants {
                warnings.push(format!("constants changed vs {ptag}"));
            }
            let d = diff::diff(&p.raw, &cur.raw);
            println!(
                "  {ptag} -> {tag}: +{}/-{} nodes, {} stats changed, {} moved, edges +{}/-{}, {} nodes touched",
                d.nodes_added.len(),
                d.nodes_removed.len(),
                d.stats_changed.len(),
                d.moved.len(),
                d.edges_added,
                d.edges_removed,
                d.nodes_touched()
            );
            changelog = Some(diff::changelog(ptag, tag, &d, &p.raw, &cur.raw));
        }
        let mut md = changelog.unwrap_or_else(|| format!("# Passive tree {tag}\n\nFirst processed version, no previous tag to diff against.\n"));
        if !warnings.is_empty() {
            md.push_str("\n## Validation warnings\n\n");
            for w in &warnings {
                md.push_str(&format!("- {w}\n"));
            }
        }
        std::fs::write(dir.join("changelog.md"), md).map_err(|e| e.to_string())?;

        let pack = Pack {
            format: PACK_FORMAT,
            version: tag.clone(),
            source_tag: tag.clone(),
            source_commit: cur.commit.clone(),
            tree: cur.raw.clone(),
        };
        let pack_bytes = postcard::to_stdvec(&pack).map_err(|e| e.to_string())?;
        let json_bytes = serde_json::to_vec_pretty(&pack).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("tree.pack"), &pack_bytes).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("tree.json"), &json_bytes).map_err(|e| e.to_string())?;
        println!(
            "{tag}: {} nodes, {} groups, pack {} KiB, {} warnings",
            cur.raw.nodes.len(),
            cur.raw.groups.len(),
            pack_bytes.len() / 1024,
            warnings.len()
        );
        for w in &warnings {
            println!("  warn: {w}");
        }
        entries.push(ManifestEntry {
            version: tag.clone(),
            source_tag: tag.clone(),
            source_commit: cur.commit.clone(),
            source_sha256: cur.sha256.clone(),
            pack_sha256: sha(&pack_bytes),
            json_sha256: sha(&json_bytes),
            nodes: cur.raw.nodes.len(),
            groups: cur.raw.groups.len(),
            warnings: warnings.len(),
        });
        prev = Some((tag.clone(), cur));
    }
    // Merge with an existing manifest so single-tag runs don't drop other versions.
    let mpath = out.join("manifest.json");
    let mut all: Vec<serde_json::Value> = std::fs::read(&mpath)
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v.get("versions").and_then(|v| v.as_array().cloned()))
        .unwrap_or_default();
    for e in entries {
        all.retain(|v| v.get("version").and_then(|v| v.as_str()) != Some(&e.version));
        all.push(serde_json::to_value(e).map_err(|e| e.to_string())?);
    }
    let rank = |v: &serde_json::Value| {
        TAGS.iter()
            .position(|t| Some(*t) == v.get("version").and_then(|v| v.as_str()))
    };
    all.sort_by_key(rank);
    let manifest = serde_json::json!({ "pack_format": PACK_FORMAT, "generator": "tree-compiler", "versions": all });
    std::fs::write(
        &mpath,
        serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}
