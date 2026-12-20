# PoB oracle

Runs [Path of Building Community (PoE2)](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2)
headless, so `crates/calc` can be checked against it and can load its game data. PoB is MIT licensed. This
folder only holds scripts. PoB itself is cloned into a git-ignored folder, and nothing exported from it is
committed (it is game-derived data with no licence).

## What gets installed

Nothing system-wide. PoB's repository ships its own LuaJIT 2.1 (`runtime/lua51.dll`) and zlib
(`runtime/zlib1.dll`). `host/` is a ~100-line Rust program that loads that `lua51.dll` with `libloading`,
sets PoB's paths and runs a Lua script, the way `HeadlessWrapper.lua` expects. No separate LuaJIT, Lua or
Python install is needed. The host currently assumes Windows (PoB's runtime folder is Windows DLLs). On
Linux or macOS you would point it at a system `libluajit-5.1` and `libz` instead.

## Setup (once)

From the main checkout (not a worktree, so every worktree finds the data through its ancestors):

```powershell
git clone --depth 1 https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2.git data/upstream/PathOfBuilding-PoE2
cargo build --release --manifest-path tools/pob-oracle/host/Cargo.toml
```

The results in `docs/calc-feasibility.md` were made with PoB commit `fe64d19` (Release 0.27.0, 2026-12-20).

## Export the data the engine loads

```powershell
tools/pob-oracle/host/target/release/pob-host.exe data/upstream/PathOfBuilding-PoE2 tools/pob-oracle/export.lua data/pob-export tools/pob-oracle/builds/*.json
```

This writes `enums`, `constants`, `classes`, `bases`, `gems`, `skills`, `statmap`, `nodes` and `lines`
(`.json`) into `data/pob-export/`. Item lines are parsed by PoB's own `ModParser`, so `lines.json` only holds
the lines of the specs given. `crates/calc` finds the folder by walking up from the working directory, or
reads it from `ARIADNE_POB_EXPORT`.

## Run the oracle

```powershell
$env:ORACLE_ALL = 1
tools/pob-oracle/host/target/release/pob-host.exe data/upstream/PathOfBuilding-PoE2 tools/pob-oracle/oracle.lua spec (Get-ChildItem tools/pob-oracle/builds/*.json) | Select-String '^\{' | ForEach-Object Line | Set-Content -Encoding utf8 data/pob-export/oracle.jsonl
```

PoB prints its own log lines on stdout. Only the lines that start with `{` are results.

Node power: for every unallocated passive node, PoB's outputs with that node added. This takes about 10 s
and writes about 4,000 lines per build:

```powershell
New-Item -ItemType Directory -Force data/pob-export/power
foreach ($b in 'ranger-la-gear','sorc-spark-gear','warrior-boneshatter') {
  tools/pob-oracle/host/target/release/pob-host.exe data/upstream/PathOfBuilding-PoE2 tools/pob-oracle/oracle.lua power tools/pob-oracle/builds/$b.json | Select-String '^\{' | ForEach-Object Line | Set-Content -Encoding utf8 data/pob-export/power/$b.jsonl
}
```

Other modes: `code <file>` loads a PoB XML or share code. `find <Class> <text>` lists passive nodes whose
text matches, with their distance from the class start (useful when writing specs).

## Compare

```powershell
cargo run -p calc --release --example compare
cargo test -p calc
```

`compare` prints PoB against Ariadne for every output of every reference build, the node-power check and
timings. The test fails on any output more than 0.5% away from PoB, and on any node whose power is off
without the engine flagging it as not modelled. Without `data/pob-export` it skips.

## Reference builds

`builds/*.json`: `{name, class, level, nodes, items, skills}`. `nodes` are target node ids, which PoB
paths from the class start like its UI does. `items` are PoB item text. `skills` holds one socket group
(`"Gem 20/0  1"` lines, active gem first, then supports). Add a build, re-run the export (its item lines
must be parsed) and the oracle, then `compare`.
