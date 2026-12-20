# Rust Ecosystem for a PoE2 Build Planner (passive tree data + rendering), as of 2026-12-20

Method note: crate versions, "last updated" dates, downloads and licenses below were pulled live from the crates.io API (`https://crates.io/api/v1/crates/<name>`) on 2026-12-20. GitHub repo push dates/stars came from the GitHub search API the same day (it then rate-limited, so some repos only have README-level detail). "Updated" = crates.io `updated_at` (last publish), not last commit. lib.rs returned HTTP 403 to automated fetches, so it was not used.

## 1. Rust crates/projects for reading PoE/PoE2 game files and data

### Takeaway
There is now a usable, actively maintained pure-Rust stack for PoE game data: **poe_data_tools** (GGPK + Bundles2 index + CDN fetch + dat parsing with the community dat-schema, Oodle via pure-Rust **oozextract**), last published 2026-12-11. Older crates (`ggpk`, `oozle`, `ooz-sys`) are stale; `poe_bundle` was republished in 2026 but has no repository link. For PoB build codes there is no dedicated Rust crate; it is trivially done with `base64` + `flate2` + `quick-xml`/`roxmltree`.

### Cited Findings

**Container / bundle / dat readers**
- **poe_data_tools** 4.0.2, updated 2026-12-11, 457 downloads, license on crates.io "MIT OR Apache-2.0", repo github.com/adamthedash/poe_data_tools — "A library for working with Path of Exile game data" — [crates.io](https://crates.io/crates/poe_data_tools)
  - GitHub repo: created 2024-11-25, pushed 2026-12-11, 35 stars, GitHub-detected license Apache-2.0 (minor discrepancy with crates.io "MIT OR Apache-2.0"); README: "Parsing tools for Path of Exile game files. Available as a standalone binary and as a rust crate", ships a FORMATS.md knowledge base; TODO list includes native async FS API, CDN batch-read scheduling, glTF mesh export; no MSRV possible due to `f16` feature — [GitHub](https://github.com/adamthedash/poe_data_tools)
  - Dependencies include `oozextract` and `murmurhash64` (under a "GGG-related" comment), `reqwest` (blocking), `tokio`, `arrow-array`/`arrow-schema` (table export), `winnow`/`annotated_parser`, `rayon`, `serde_json` — [docs.rs Cargo.toml.orig](https://docs.rs/crate/poe_data_tools/latest/source/Cargo.toml.orig)
  - Has `fs/ggpk.rs` and bundle-index (`_.index.bin`) handling, a `dat` module with `ivy_schema.rs` that fetches `schema.min.json` from poe-tool-dev/dat-schema releases with local cache fallback, and a `file_parsers` module — [docs.rs 1.0.0 source](https://docs.rs/crate/poe_data_tools/1.0.0/source/src/)
  - README lists file formats incl. `.psg` = "Passive Skill Graphic, Binary" and `.pjd` = "Passive Jewel Data" (i.e., the binary passive-tree graph files) — [GitHub](https://github.com/adamthedash/poe_data_tools)
- **poe_data_tools-cli** 2.2.2, updated 2026-12-11; `dump-tables` command applies community schemas to extract dat tables to accessible formats — [crates.io](https://crates.io/crates/poe_data_tools-cli); [docs.rs README](https://docs.rs/crate/poe_data_tools-cli/2.0.0/source/README.md)
- **ggpk** 1.2.2, updated 2022-11-13 (stale), LGPL-3.0-only, 6,215 downloads — "Library for GGPK container format used by the game Path of Exile"; reads GGPK only, not bundles — [crates.io](https://crates.io/crates/ggpk); [docs.rs](https://docs.rs/crate/ggpk/latest). GitHub ex-nihil/ggpk last push 2022-11-13, 12 stars — [GitHub](https://github.com/ex-nihil/ggpk)
- **poe_bundle** 0.2.1, updated 2026-08-15, LGPL-3.0-only, 7,608 downloads, **no repository URL on crates.io** — "Library for extracting Oodle bundles used by the game Path of Exile" — [crates.io](https://crates.io/crates/poe_bundle). The 0.1.x line used the `ggpk` crate and a C++ fork of ooz (needs C++ toolchain) — [docs.rs 0.1.5](https://docs.rs/crate/poe_bundle/latest)
- **ex-nihil/poe-query** — "Performs jq-like queries directly against a Path of Exile installation", Rust, pushed 2026-08-15, 4 stars — [GitHub](https://github.com/ex-nihil/poe-query)
- **shadr/ggpkviewer** — "Set of tools for getting Path of Exile files", Rust, last push 2025-06-17 — [GitHub](https://github.com/shadr/ggpkviewer)
- **juddisjudd/ggpk-explorer** (GPL-3.0, Rust, created 2025-12-23, pushed 2026-12-16, 62 stars) — the most feature-complete Rust PoE/PoE2 asset explorer: — [GitHub](https://github.com/juddisjudd/ggpk-explorer)
  - opens standalone `content.ggpk`, Steam `Bundles2/` directly, and falls back to the official CDN for missing bundles (can read uninstalled patches); separate PoE1/PoE2 caches with a toggle
  - "Schema-driven table view for PoE 1 & 2" using poe-tool-dev/dat-schema, FK navigation, JSON/CSV export, guessed types for unschema'd tables
  - DDS viewing (all BC/DXT variants), PoE2 `.dds.header` streaming stubs as thumbnails
  - **PSG viewer "Renders the character, atlas, Chayula and Royale skill graphs the way the game lays them out"**, node hover tooltips; exports GGG web-export layout and **PoB `src/TreeData` folders for either game**
  - Oodle via native `ooz` (git submodule); 3D preview uses OpenGL 3.3. GUI framework not named on README.
- Schema source of truth: **poe-tool-dev/dat-schema** ("source of truth schema for dat files", CI exports to JSON) — [GitHub](https://github.com/exilekit/dat-schema) (search result link; note the URL redirected under an `exilekit` org in search results — verify canonical org)

**Oodle decompression**
- **oozextract** 0.5.7, updated 2026-10-27, MIT, 46,484 downloads, repo lvlvllvlvllvlvl/oozextract — "Open source Kraken / Mermaid / Selkie / Leviathan / LZNA / Bitknit decompressor"; pure Rust (module layout `algorithm`, `decoder`, `ooz`); README: "it's probably fuzz safe" — [crates.io](https://crates.io/crates/oozextract); [docs.rs source](https://docs.rs/crate/oozextract/0.5.4/source/src/ooz/mod.rs); [README](https://raw.githubusercontent.com/lvlvllvlvllvlvl/oozextract/master/README.md). Used by poe_data_tools.
- **primase-oozextract** 0.0.0, updated 2026-10-27 — "Pure-Rust Oodle decompressor: Kraken, Mermaid, Selkie, Leviathan, LZNA, Bitknit and LZB16" (very early) — [crates.io](https://crates.io/crates/primase-oozextract)
- **oozle** 0.1.5, updated 2023-04-12 (stale), GPL-3.0-or-later — implements powzix's ooz via CXX (C++ interop), not pure Rust — [crates.io](https://crates.io/crates/oozle); [docs.rs](https://docs.rs/crate/oozle/0.1.2)
- **ooz-sys** 0.0.0, updated 2021-12-29, GPL-3.0-or-later — "Rust bindings to powzix's ooz" (abandoned placeholder-ish) — [crates.io](https://crates.io/crates/ooz-sys)
- **oodle-safe** 0.2.0 / **oodle-sys** 0.2.0, updated 2024-05-28, MIT — bindings to the proprietary Oodle library — [crates.io oodle-safe](https://crates.io/crates/oodle-safe); [crates.io oodle-sys](https://crates.io/crates/oodle-sys)
- **oodle** 0.2.0, updated 2026-02-05, MIT — loads proprietary `oo2core` shared library at runtime via libloading — [crates.io](https://crates.io/crates/oodle); [docs.rs](https://docs.rs/crate/oodle/latest)
- **kraken-decode** 0.1.2 (2026-11-15) — clean-room, no_std, no-unsafe Kraken byte-stream decoder for Palworld saves (only a subset of Kraken; not a PoE drop-in) — [crates.io](https://crates.io/crates/kraken-decode)
- No crates named `ooz-rs` or `ooz` exist on crates.io (API 404) — [crates.io API](https://crates.io/api/v1/crates/ooz-rs)

**APIs / trade / item text / PoB**
- **poe-trade** / **poe-parser** / **poe-data** 0.1.0 (all 2026-12-10, MIT, repo djaiss/rust-poe-trade) — trade filters/queries/rate limiting; port of Awakened PoE Trade item parser; embedded APT game data — [crates.io poe-trade](https://crates.io/crates/poe-trade); [poe-parser](https://crates.io/crates/poe-parser); [poe-data](https://crates.io/crates/poe-data)
- **poe-api-client** 0.1.3 (2024-03-13) and **poe-types** 0.1.2 (2024-01-08), MIT — official PoE API client/types (stale) — [crates.io poe-types](https://crates.io/crates/poe-types)
- **poe-item-parser** 0.1.0 (2025-07-02) — item text parser — [crates.io](https://crates.io/crates/poe-item-parser)
- **poe-ninja** 0.1.1 (2021-11-04, stale) — [crates.io](https://crates.io/crates/poe-ninja); **ezomyte** 0.0.2 (2018, dead) — [crates.io](https://crates.io/crates/ezomyte)
- **pyoe2-craftpath** 0.5.1 (2025-12-12, MIT) — PoE2 crafting path finder — [crates.io](https://crates.io/crates/pyoe2-craftpath)
- **poe2-agent** 0.5.0 (2026-04-14) — "AI agent for Path of Exile 2 build analysis" — [crates.io](https://crates.io/crates/poe2-agent)
- **rtce** 0.14.0 (2026-12-01) — "RPG theorycraft engine: game algorithms as configuration, compiled once into fast, allocation-free evaluation plans" (generic; tagged under poe2 search) — [crates.io](https://crates.io/crates/rtce)
- No crate for stat-description parsing or PoB code decoding was found on crates.io (searches "path of building", "poe", "path of exile") — [crates.io search](https://crates.io/search?q=path%20of%20exile)
- PoB code pipeline used by other-language implementations: base64 decode -> zlib inflate (tolerant `wbits`) -> XML; reverse for export. Go: `go-pob` `DecodeDecompress` / `CompressEncode` — [pkg.go.dev go-pob](https://pkg.go.dev/github.com/Vilsol/go-pob/builds); Python: [PoB-Build-Decompressor](https://www.github.com/AxelBcr/PoB-Build-Decompressor)
- Rust building blocks: **base64** 0.23.1 (2026-08-04), **flate2** 1.1.11 (2026-11-06), **quick-xml** 0.42.0 (2026-08-22), **roxmltree** 0.21.3 (2026-12-11) — [crates.io base64](https://crates.io/crates/base64); [flate2](https://crates.io/crates/flate2); [quick-xml](https://crates.io/crates/quick-xml); [roxmltree](https://crates.io/crates/roxmltree)

### Inferences
- Recommended data-extraction stack: `poe_data_tools` (lib) for GGPK/Bundles2/CDN + dat tables, which brings pure-Rust `oozextract` (MIT) and avoids C++ toolchains and GPL/LGPL contamination (ggpk/poe_bundle are LGPL; oozle/ooz-sys GPL; ggpk-explorer GPL — read it for reference, don't copy code into a non-GPL project).
- For the passive tree specifically, it is simpler to consume GGG's official `poe2-skilltree-export` JSON or PoB2's `src/TreeData` than to parse `.psg` binaries; but ggpk-explorer proves `.psg` -> PoB TreeData conversion is achievable in Rust for patch-day independence.
- PoB code decoding is ~30 lines with base64 (URL-safe alphabet) + flate2 ZlibDecoder + quick-xml/serde.

### Gaps
- Could not confirm whether poe_data_tools explicitly handles PoE2 `.datc64` and PoE2-specific schema version selection (docs did not mention PoE2); ggpk-explorer explicitly does. Check `poe_data_tools` FORMATS.md / changelog.
- poe_bundle 0.2.x backend (ooz C++ vs pure Rust) and repo location unknown.
- No Rust stat_descriptions.txt parser found; would need to port from RePoE (Python) or PyPoE.

## 2. Existing Rust PoE/PoE2 planners and tree viewers to learn from

### Takeaway
Several Rust PoB ports appeared in 2026: **PathOfBuildingMK2** (wgpu-backed SimpleGraphic clone, desktop + web), **ArtemNA/PathOfBuilding-rust** (full PoE1 rewrite, now archived), **ackness/pobr** (PoE2, Rust->WASM engine + React UI), plus **poe2-build-lab** (Rust + headless LuaJIT PoB2). None is a mature, standalone PoE2 Rust tree renderer library you can depend on, but they are rich reference architectures.

### Cited Findings
- **ackness/pobr** — MIT, Rust, created 2026-06-04, pushed 2026-12-20, 15 stars; "Open-source Path of Exile 2 build planner in your browser"; imports PoB2 codes / WeGame links; beta, "Game-mechanic coverage is still incomplete"; live at pobr.win — [GitHub](https://github.com/ackness/pobr)
  - "The Rust calculation engine is shared by its WebAssembly app and CLI"; React/TypeScript + Vite frontend in `web/`; workspace of "eight Rust libraries, two apps and two Rust tools"; game data from `ackness/repoe` (RePoE fork decoded from PoE2 client), pinned in `pipeline/data.lock.json`; PoB2 Lua used as calculation reference/test oracle — [GitHub](https://github.com/ackness/pobr)
- **jonatanferm/PathOfBuildingMK2** — Rust, created 2026-05-08, pushed 2026-11-13, no license listed; Rust port of PoB Community v2.67.2 (PoE1); crates `pob-calc` (hand-ported calcs), `pob-modparser` (port of ModParser.lua), `pob-gamedata` (data dumped to `data.bin`), `pob-sg` + `pob-sg-wgpu` (SimpleGraphic equivalent on wgpu), `pob-host` (desktop + web host), `app/pob-web` (wasm32 + Trunk); PoB under LuaJIT used only as test oracle via `pob-oracle`; "No shipping crate depends on mlua" — [GitHub](https://github.com/jonatanferm/PathOfBuildingMK2)
- **ArtemNA/PathOfBuilding-rust** — MIT, created 2026-11-01, archived; "complete rewrite" of PoB Community (PoE1) incl. calc engine and whole desktop UI; "No Lua runs in it"; 426 reference builds match bit-for-bit on ~320,000 values; power calc ~2.3 s vs ~15 s, peak memory 461 MB vs 757 MB; last release 0.2.10 on PoB 2.69.0; workspace crates incl. `pob-data`, `pob-parser`, `pob-build`, `pob-tree`, `pob-items`, `unsafe_code = "forbid"`; Linux needs Vulkan/OpenGL driver — [GitHub](https://github.com/ArtemNA/PathOfBuilding-rust); [Cargo.toml](https://raw.githubusercontent.com/ArtemNA/PathOfBuilding-rust/main/Cargo.toml)
- **ponchione/poe2-build-lab** — Rust, created 2026-12-12; pairs headless PathOfBuilding-PoE2 (LuaJIT) calcs with "a Rust 1.0 passive-tree legality solver", SQLite+FTS5 index, GGG `.build` exporter, MCP server, and local web skill-tree workbench; tracks `poe2-skilltree-export` upstream — [GitHub](https://github.com/ponchione/poe2-build-lab)
- **iceM0nger/PathOfBuilding-reDESiGN** — "Native GTK4 + libadwaita build planner for Path of Exile 2 on Linux, built on the Path of Building engine", Rust, created 2026-12-15 — [GitHub search API result](https://github.com/iceM0nger/PathOfBuilding-reDESiGN)
- **Kappach1n0D3V/poe2-tracker** — "Native Windows PoE 2 build tracker ... character sync through Path of Building 2, passive trees, gear and gems" (Rust) — [GitHub](https://github.com/Kappach1n0D3V/poe2-tracker)
- **kamcs-dev/Poe-Tree-Optimizer** — "A Path of Exile passive skill tree optimizer written in Rust", last push 2026-05-28 — [GitHub](https://github.com/kamcs-dev/Poe-Tree-Optimizer)
- **TehGoat/rs_poebuilder** — earlier PoB-to-Rust port attempt, last push 2022-08-14 (dead) — [GitHub](https://github.com/TehGoat/rs_poebuilder)
- **HeroSiegePlanner/HSPlanner** — "PathOfBuilding-like tool for Hero Siege", Rust, MIT, 28 stars (non-PoE but same problem shape) — [GitHub](https://github.com/HeroSiegePlanner/HSPlanner)
- **NikIsImba/path_of_rust** — despite the name, setup uses `bun install` (JS/TS stack), PoE1 — [GitHub](https://github.com/NikIsImba/path_of_rust)
- Many Rust PoE2 companion apps (price checkers/overlays) exist, e.g., `VicenteAGP/poe2-companion` (Rust + egui), `knkrc/exile-lens` (Rust + Tauri), `DemOnJR/sigil` (Rust, GPUI), `mttzzz/poe2-oracle` ("Native Rust, no Electron") — [GitHub search](https://github.com/search?q=poe2+language%3Arust&type=repositories)
- Non-Rust references: `rajtik76/poe2-toolkit` (TypeScript: GGPK access + passive-tree extractors and tree renderers); `poe2-tools/poe2-build-planner` (offline web app for PoE2 `.build` files); GGG's `poe2-skilltree-export` — [poe2-toolkit](https://awesome.ecosyste.ms/projects/github.com%2Frajtik76%2Fpoe2-toolkit); [poe2-build-planner](https://github.com/poe2-tools/poe2-build-planner); [poe2-skilltree-export](https://github.com/grindinggear/poe2-skilltree-export/releases)
- HoldMyBeer-gg/pobios — PoB for iPad running PoB's own engine with a Metal passive tree (SwiftUI; not Rust, but a native tree renderer reference) — [GitHub search API result](https://github.com/HoldMyBeer-gg/pobios)

### Inferences
- Two proven architectural patterns: (a) hand-port PoB calcs to Rust with PoB-under-LuaJIT as a differential test oracle (MK2, ArtemNA); (b) keep PoB2 Lua for calcs and do Rust only for data/tree/UI (poe2-build-lab). Pattern (a) has very high parity effort (ArtemNA needed 426 golden builds) and ArtemNA's project was archived within ~6 weeks of creation, suggesting maintenance burden.
- pobr is the closest analogue (PoE2, Rust engine, WASM, web UI) and worth studying for crate split and data pipeline.

### Gaps
- Rendering technology used by pobr's tree (canvas/WebGL/SVG) and by ArtemNA's UI was not stated in READMEs; would require reading source.
- Licenses for PathOfBuildingMK2 and poe2-build-lab not declared (treat as all-rights-reserved).

## 3. Rendering options for the passive tree (~1500+ nodes, ~3000 sprites, arcs, zoom/pan, hit-testing, tooltips)

### Takeaway
For a desktop-first Rust app, **egui/eframe 0.38 with a custom `Painter` (or `egui::Scene`) + `rstar` hit-testing** is the lowest-friction path and also compiles to web; **Bevy 0.20** is overkill for UI-heavy planners but has built-in sprite picking; for max sprite throughput or a custom look, **wgpu** directly (as PathOfBuildingMK2 does) or **vello** for anti-aliased arcs. Tauri 3 (alpha) + a WebGL/PixiJS canvas is viable if a web-tech UI is preferred.

### Cited Findings
Current versions (crates.io API, 2026-12-20):
- **egui** 0.38.1 / **eframe** 0.38.1, updated 2026-12-15, MIT OR Apache-2.0 — "immediate mode GUI that runs on both web and native" — [crates.io egui](https://crates.io/crates/egui); [eframe](https://crates.io/crates/eframe)
- **egui_plot** 0.39.0, 2026-12-01 — [crates.io](https://crates.io/crates/egui_plot)
- **bevy** 0.20.1, 2026-10-28; **bevy_egui** 0.43.2 (2026-12-11); **bevy_pancam** 0.22.0 (2026-10-16, pan-by-drag camera) — [bevy](https://crates.io/crates/bevy); [bevy_egui](https://crates.io/crates/bevy_egui); [bevy_pancam](https://crates.io/crates/bevy_pancam)
- **iced** 0.14.0, last publish 2025-12-07 (a year without a release) — [crates.io](https://crates.io/crates/iced)
- **slint** 1.19.1, 2026-11-24, license GPL-3.0-only OR Slint Royalty-free 2.0 OR Slint Software 3.0 — [crates.io](https://crates.io/crates/slint)
- **tauri** 3.0.0-alpha.7, 2026-12-13 (v3 still alpha) — [crates.io](https://crates.io/crates/tauri)
- **wgpu** 31.0.1, 2026-12-05 — [crates.io](https://crates.io/crates/wgpu)
- **macroquad** 0.4.16, 2026-07-30 — [crates.io](https://crates.io/crates/macroquad)
- **vello** 0.12.1, 2026-12-07 ("A GPU compute-centric 2D renderer"); **kurbo** 0.13.2 (2026-12-17, 2D curves incl. arcs); **lyon** 1.0.19 (2026-03-08, GPU tessellation); **femtovg** 0.29.1 (2026-12-05, antialiased 2D vector drawing); **tiny-skia** 0.12.0 (2026-02-02, CPU) — [vello](https://crates.io/crates/vello); [kurbo](https://crates.io/crates/kurbo); [lyon](https://crates.io/crates/lyon); [femtovg](https://crates.io/crates/femtovg); [tiny-skia](https://crates.io/crates/tiny-skia)
- **rstar** 0.14.0, 2026-11-01, MIT OR Apache-2.0 — "An R*-tree spatial index" (nearest-neighbour / envelope queries for hit testing and viewport culling) — [crates.io](https://crates.io/crates/rstar)

egui specifics:
- `egui::Scene` (since 0.31) is "A container that allows you to zoom and pan ... similar to ScrollArea but supports zooming, has no scroll bars"; zoom-in requires widening zoom range; "text rendering becomes blurry when you zoom in" (egui issue #4813); `register_pan_and_zoom` helper — [docs.rs egui Scene](https://docs.rs/egui/0.34.3/egui/containers/struct.Scene.html)
- rerun's `re_ui::zoom_pan_area` is a lighter self-contained pan/zoom area drawing on a separate layer with a transform — [rerun source](https://ref.rerun.io/docs/rust/stable/src/re_ui/zoom_pan_area.rs.html)
- No egui-specific benchmark for thousands of textured shapes in a Scene was found; general large-canvas guidance: cull off-screen shapes, simplify at low zoom, separate static layers — [tldraw performance](https://tldraw.dev/sdk-features/performance)

Bevy specifics:
- Built-in sprite picking: the backend picks a sprite only when the pointer is over an opaque pixel by default (0.17), whereas 0.15 tested sprite bounds — [Bevy sprite picking example](https://bevy.org/examples/picking/sprite-picking/); [docs.rs bevy 0.15.2 example](https://docs.rs/bevy/0.15.2/src/sprite_picking/sprite_picking.rs.html)
- bevy_mod_picking has been upstreamed into Bevy (bevy_picking) — [docs.rs bevy_picking](https://docs.rs/crate/bevy_picking/0.18.1)

Prior art for GPU-backed tree in Rust:
- PathOfBuildingMK2 renders PoB's UI (incl. tree) via `pob-sg-wgpu`, a SimpleGraphic-equivalent draw API on wgpu, shipping both desktop and wasm32 web — [GitHub](https://github.com/jonatanferm/PathOfBuildingMK2)
- ggpk-explorer renders the PSG skill graphs with hover tooltips in a Rust desktop app — [GitHub](https://github.com/juddisjudd/ggpk-explorer)

DDS / BC texture loading (PoE art is DDS, BC-compressed):
- **image_dds** 0.7.2 (2025-03-13, MIT) — "Convert images to and from compressed DDS formats" — [crates.io](https://crates.io/crates/image_dds)
- **bcdec_rs** 0.2.1 (2026-10-22, MIT) — "Safe, no_std, pure Rust port of bcdec" (BC1–BC7 decode, same author repo as image_dds) — [crates.io](https://crates.io/crates/bcdec_rs)
- **ddsfile** 0.6.0 (2026-04-04, MIT) — DDS header/container parser/composer — [crates.io](https://crates.io/crates/ddsfile)
- **texture2ddecoder** 0.1.2 (2025-03-21) — pure Rust no-std texture decoder — [crates.io](https://crates.io/crates/texture2ddecoder)
- **intel_tex_2** 0.5.0 (2025-07-02) — ISPC texture *compressor* bindings (encode only; not needed for loading) — [crates.io](https://crates.io/crates/intel_tex_2)
- PoE2 ships `.dds.header` streaming stubs alongside textures (ggpk-explorer handles them) — [GitHub](https://github.com/juddisjudd/ggpk-explorer)

### Inferences
- Scale check: ~1500 nodes, ~3000 sprites and a few thousand arc/line segments is small for any GPU path. egui batches textured quads into meshes per texture, so packing node/frame icons into a few atlases (as GGG's export already does) keeps draw calls low; tessellated arcs via `Painter`/`epaint` `PathShape` or pre-flattened polylines are fine at this scale. Cull via rstar envelope query of the visible rect.
- Hit testing: build an `RTree<NodeEntry>` in tree-space once; on hover transform mouse -> tree-space and do `nearest_neighbor` with radius check. This is renderer-agnostic and works identically in egui, Bevy, wgpu, or a WASM build.
- Text: egui text blurs under Scene zoom; render tooltips in screen space (egui `Tooltip`/`show_tooltip_at_pointer`) rather than inside the zoomed scene, and draw node labels only at high zoom.
- Bevy: best if you want shaders/animations (glows, particle effects), but UI panels (items, gems, calcs) are weaker than egui; bevy_egui bridges both at the cost of complexity and a heavy dependency tree.
- iced: canvas with many primitives historically needed cache layering; iced's last publish was Dec 2025, so momentum is lower.
- Slint: dual/commercial license constraints; less suited to free-form zoomable canvases.
- Tauri: lets you reuse web tree renderers (PixiJS/WebGL, like pobr's React UI or the TypeScript poe2-toolkit renderers) with a Rust backend for data + calcs; v3 is alpha, so pin Tauri 2.x for stability.
- DDS: `ddsfile` + `bcdec_rs` (or `image_dds` which wraps both directions) decode BC textures to RGBA for egui textures; alternatively upload BC directly to wgpu (BC formats are core on desktop, not on WebGL/most mobile) for memory savings.

### Gaps
- No published frame-time benchmarks for egui vs Bevy vs vello at ~3000 sprites found.
- Could not verify whether iced has had commits after 0.14 (only crates.io publish date checked); iced discourse was unreachable (DNS failure).
- Whether PoE2 UI art for the tree is BC7 vs BC1/3 not confirmed in sources here.

## 4. Lua/JSON parsing for PoB tree data, and recommended architecture

### Takeaway
Prefer GGG's official `poe2-skilltree-export` JSON with `serde_json` as the primary tree source; if you need PoB2's `tree.lua`/`TreeData`, either evaluate it with **mlua** (Lua 5.1/LuaJIT/Luau, very active) at build time and dump to JSON/bincode, or parse statically with **full_moon** (lossless Lua parser). Recommended workspace: `data` (extraction/codegen, build-time) -> `model` (typed tree/stat structs, serde) -> `calc` (pure, deterministic, WASM-compatible) -> `render` (renderer-agnostic geometry + rstar) -> `app` (egui or Tauri shell).

### Cited Findings
- **mlua** 0.12.3, 2026-11-22, MIT — "High level bindings to Lua 5.5/5.4/5.3/5.2/5.1 (including LuaJIT) and Luau" — [crates.io](https://crates.io/crates/mlua)
- **full_moon** 3.2.0, 2026-12-15, MPL-2.0 — "A lossless Lua parser" — [crates.io](https://crates.io/crates/full_moon)
- **piccolo** 0.3.3, 2024-06-16 — "Stackless Lua VM implemented in pure Rust" (stale; would avoid C toolchain, incl. for WASM) — [crates.io](https://crates.io/crates/piccolo)
- PathOfBuildingMK2 uses a build-time `pob-dump` tool that "boots PoB under LuaJIT and dumps its `data` table to `data/dump/` (`data.bin`)"; shipping crates do not depend on mlua — [GitHub](https://github.com/jonatanferm/PathOfBuildingMK2)
- ArtemNA/PathOfBuilding-rust: "No Lua runs in it"; game data and art not in repo; split into `pob-data`, `pob-parser`, `pob-build`, `pob-tree`, `pob-items` crates; `serde_json` with `preserve_order` (order-sensitive parity) — [GitHub](https://github.com/ArtemNA/PathOfBuilding-rust); [Cargo.toml](https://raw.githubusercontent.com/ArtemNA/PathOfBuilding-rust/main/Cargo.toml)
- ArtemNA notes "Tree images can differ from the original by a few pixels, because the order of `pairs` in the original differs from run to run" (Lua table iteration order matters for parity) — [GitHub](https://github.com/ArtemNA/PathOfBuilding-rust)
- pobr: Rust calc engine shared between WASM app and CLI; data compiled locally from a pinned RePoE fork via a `pipeline/` step; PoB2 Lua as oracle — [GitHub](https://github.com/ackness/pobr)
- poe2-build-lab: Rust passive-tree legality solver + headless PoB2 LuaJIT for calcs; upstream bump qualifies latest PoB2 and `poe2-skilltree-export` before updating `vendor.lock` — [GitHub](https://github.com/ponchione/poe2-build-lab)
- GGG publishes official PoE2 skill tree exports — [grindinggear/poe2-skilltree-export releases](https://github.com/grindinggear/poe2-skilltree-export/releases)

### Inferences
- Suggested crate layout (synthesis of the above):
  1. `poe2-data` (build-time/CLI): `poe_data_tools` + `oozextract` to pull dat tables, stat descriptions, DDS art; plus a loader for `poe2-skilltree-export` JSON; emits versioned, compact assets (JSON for debugging, `bincode`/`postcard` for shipping) and texture atlases.
  2. `poe2-model`: serde types for nodes, groups, orbits/orbit radii, connections, ascendancies, stats; pure logic for orbit-angle -> position, arc geometry, pathing (BFS/shortest path for point allocation).
  3. `poe2-calc`: deterministic, no I/O, `#![forbid(unsafe_code)]`, wasm32-compatible; differential tests against headless PoB2 via mlua/LuaJIT in a dev-only crate (the MK2/pobr pattern).
  4. `poe2-tree-view`: renderer-agnostic scene (sprite instances, arc polylines, z-layers) + `rstar` index + camera math; thin adapters for egui (`Painter`) and optionally wgpu/WebGL.
  5. `app`: eframe for native + web (single codebase), or Tauri if a JS tree renderer is chosen.
  6. `pob-codec`: base64-url + flate2 zlib + quick-xml for PoB2 import/export.
- Keep mlua out of shipping crates (licensing simple, wasm-friendly); use it only in dev/oracle and data-dump tooling.

### Gaps
- Exact JSON schema of the current `poe2-skilltree-export` (field names for orbits, sprites, ascendancies) not verified here; covered by other research notes presumably.
- No Rust crate found that parses PoE `stat_descriptions` files; porting effort unknown.
