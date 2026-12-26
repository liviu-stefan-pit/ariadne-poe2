# Roadmap and work split

How the planner gets built without one giant session: small work packages, each with
its own files, its own session (or subagent), and the cheapest model that can do it well.
Research behind this: `reports/PoE2 passive tree data sources.md`.

## Rules for every package

- One package = one session, one git branch/worktree, one crate or module it owns.
  Two sessions never edit the same files at the same time.
- Tests only for critical logic (geometry, pathing, codecs, data loading). For UI,
  run the app and look at it.
- Every package ends with: `cargo build`, critical tests green, app launched and checked
  if it touches the UI, short note of what changed.
- An Opus review pass on each package before it is merged.

## Performance is the product

Being much faster than the planner websites is the main reason Ariadne exists. Every package is held to this budget
(release build, real 1.0 tree with GGG art, maximized window on a mid-range PC):

- **Frame:** steady at the monitor's refresh rate (144 Hz target), frame CPU under 4 ms, tree painting under 1.5 ms,
  whether zoomed out on the whole tree or zoomed in.
- **Interaction:** hover, path preview, search and allocation respond within one frame. No hitch when panning.
- **Startup:** window to fully drawn tree in under 1 second (warm), with the data and atlases loaded once.
- **Memory:** under 300 MB.
- **Rules:** no per-frame heap allocation in the paint loop, nothing per frame that is O(all nodes) when an index can
  answer it, heavy work precomputed or cached. A package that regresses these numbers isn't done.
- **Trade-offs:** a feature that brings real value may cost a little (a fraction of a millisecond per frame, a few
  milliseconds on an action), as long as it's measured, stated in the package report and stays inside the budget.
  Never a cost the user can feel: no stalls, no multi-second waits, nothing that drops below the refresh rate.
- When plain egui shapes stop being enough, switch the tree to an `egui_wgpu` paint callback with instanced sprite quads
  and a cached edge mesh. The crate layout already allows that.

## Model per kind of work

| Kind of work | Model | Why |
|---|---|---|
| Architecture, allocation rules, rendering fidelity, calc engine, reviews | Opus | Subtle rules, easy to get wrong silently |
| Normal features with a clear spec (UI panels, codecs, diff view, compiler) | Sonnet | Good quality at a fraction of the cost |
| Mechanical work (README, CI, notices, lint fixes, data plumbing, renames) | Haiku | Fast, cheap, low risk |

## Phase 0: in progress

- **P0 Real tree with GGG art** (Opus, session `rust-scaffold`): workspace, loader for
  `data/upstream/poe2-skilltree-export`, egui painter, sprites, pan/zoom/allocate.
  Everything below waits for this to land.

## Phase 1: parallel packages (each owns separate files)

| Id | Package | Owns | Model | Depends on |
|---|---|---|---|---|
| A | Tree pack compiler: reads each tag 0.4.0..1.0.0, validates positions/edges, writes versioned packs | new crate `crates/tree-compiler` | Sonnet | P0 |
| B | Interop: PoB code decode/encode, GGG `.build` read/write, tree URL v6/v7 | new crate `crates/build-codec` | Sonnet | P0 (node id map) |
| C | Allocation rules: class/ascendancy pick, ascendancy points, 3 weapon sets, attribute choices, point budgets from data | `crates/planner-core` | Opus | P0 |
| D | Find and focus: stat/name search with highlight, hide or fade nodes outside your focus, tag nodes by theme, rule-based hide filters (`flask AND NOT charges`), filter presets saved/loaded as files | `crates/app/src/search.rs`, `focus.rs` | Sonnet | P0 |
| E | Stats panel: sum of allocated node stats, before/after preview on hover | `crates/app/src/stats.rs` (+ RePoE overlay later) | Sonnet | P0 |
| F | Web build: wasm target, trunk setup, check loading GGG files from GitHub (CORS) | `web/`, build config | Sonnet | P0 |
| G | Project hygiene: CI (build, clippy, tests), GGG non-affiliation notice, README | `.github/`, docs | Haiku | none |

The UI packages (D, E) each get their own module and touch `main.rs` only to register a panel.
Whichever lands second rebases.

## Phase 2: after phase 1

- **H Patch diff**: compare two tree versions, show added/removed/changed nodes (Sonnet).
- **I Import/export and sharing** (user asked): export the build as a share code to copy and paste between players
  (PoB-compatible code), save/load build files, export `.build` for the in-game planner, import from a pasted PoB code
  or share link. No hosting of our own: sharing is copy/paste or files (Sonnet, needs B and C; codecs already in
  `crates/build-codec`).
- **J Calc engine**: stats to numbers, starting small (Opus).
- **M Compare and respec** (user priority 1): load two builds (or current vs target), show on the tree which nodes to
  refund, which to allocate and which stay, with counts per weapon set and ascendancy, and the respec cost.
  Gold cost per refund isn't in any source found yet; show the refund count until it's confirmed (Sonnet, needs B, C).
- **N Levelling order** (user priority 2): number allocated nodes in the order to take them, drag to reorder, mark
  level breakpoints, follow-along view while playing; maps onto `.build` `level_interval` on export (Sonnet, needs B, C).
- **E+ Hover stat change** (user priority 3): the hover tooltip already shows the node and the path to it; add the
  total stat change of allocating that path (or refunding), as part of package E (Sonnet).
- **P Modern dark theme** (user asked; next batch): replace the light menu bar with a dark, modern look that matches
  the tree: one `crates/app/src/theme.rs` that sets egui `Visuals`/`Style` once at startup (dark panels, soft rounded
  corners, spacing, one accent colour matching the soft-green highlight, a clean font), dark window title bar on
  Windows if eframe allows it. Zero per-frame cost: colours and spacing only, no shaders, blur or animations, no extra
  startup time beyond a font if one is embedded. Measure before/after (Sonnet).
- **O Node suggestions** (optional, off by default, no AI; drop it if it can't be made reliable):
  - *Stage 1, affinity:* read the stat ids of allocated nodes (RePoE gives numeric stat ids per node), weight them into
    a build profile (e.g. projectile damage, attack speed, Whirlwind-related), score reachable nodes by profile match
    per point spent, suggest the top few with the reason ("matches projectile damage, 2 points away"). Deterministic
    and explainable, but it only says a node *fits*, not that it's *strongest*.
  - *Stage 2, node power:* once the calc engine (J) exists, compute DPS/EHP with and without each candidate path and
    rank by gain per point, like PoB's power heatmap. Trust comes from checking the engine against headless PoB2 on a
    set of reference builds (PoB2 is community-checked against the game); show "unsupported mechanic" instead of a
    number when the engine doesn't model something (Opus).
- **L Jewels**: socket jewels into jewel sockets, radius jewels, and the hidden sockets that only a special jewel
  reveals (the "Sinister" sockets, ids `voices_jewel_slot*`, and "Zarokh's Gift"). The loader currently drops those
  hidden sockets; switch it to keep them with a "revealed by jewel" flag and show them once the unlocking jewel is
  socketed (Opus).
- **K Build sources**: open-in-browser links to build sites, import from pasted links only (Haiku).
- **S Agent control API (MCP)**: start after the current UI batch (ascendancy centre, search/hide/attribute fixes)
  is merged. Goal: an AI agent (e.g. Claude, driven by voice) can open Ariadne, understand what is on screen and act
  on it: "allocate this node and that one, then propose changes for the rest".
  - One command layer: every user action (allocate, refund, hide/unhide, pick attribute, search, set class or
    ascendancy, import/export, camera focus) becomes a named command that both the UI and the API call, so the two
    never drift apart.
  - A small MCP server inside the app (opt-in setting, localhost only, off by default, no network exposure), with
    tools to read state (build, points, stats, node details by name or id, search results, what is visible) and
    tools to run the commands above. Suggestions (O) and the calc engine (J) are exposed as read tools.
  - The app ships its own short description of what it does and its commands, so an agent needs no extra docs.
  - Must cost nothing when off; when on, API calls run between frames and never stall rendering (Opus for the
    command layer and design, Sonnet for the tool wrappers).
  - **Status: first version built** (branch `claude/agent-api-6f191d`). Command layer in `crates/app/src/command.rs`
    (UI routed through it); MCP server in `crates/app/src/agent/` with 23 tools, `--mcp` stdio mode (drives the open window
    through a local link, on by default) and an opt-in HTTP mode in Settings. How to connect: [agent-api.md](agent-api.md). Not yet commands: filter rules and presets,
    levelling order, compare, weapon-set mode, the calc engine (J) and a "what is visible on screen" read.

## Publishing

- **Q Web version on Cloudflare Pages** (expands F): the egui app built to WebAssembly with `trunk` (an HTML page,
  JS glue and a `.wasm` file) deployed as a static site to Cloudflare Pages. Everything runs in the browser; no server.
  - Keep every file under Pages' 25 MB per-file limit (optimised release wasm, `wasm-opt`, compressed).
  - Tree data and GGG art: don't re-host GGG's unlicensed files on our domain. Load them at runtime from GGG's
    GitHub repo if its CORS headers allow it (unverified: test first); otherwise decide with the user.
  - Saving builds works through browser downloads/uploads and local storage instead of files.
  - Deploy from GitHub Actions on pushes to `main` (Cloudflare API token as a repo secret, set by the user).
- **R Windows app in the Microsoft Store**: package as MSIX (the Store signs it, so users get no unknown-publisher
  warnings). Needs the user's Microsoft Partner Center account; the build/packaging step can be automated in CI.
  Store listing must carry the GGG non-affiliation notice and no GGG logos.
  - **Status: package built** by `tools/build-msix.ps1`. Left: the owner's account, name and listing. Steps and listing
    text: [microsoft-store.md](microsoft-store.md).

## Open questions for later

- Which `weapon_set` numbering the game reads in `.build` files (needs a PC with the game).
