# Ariadne

A fast, free, native build planner for Path of Exile 2, written in Rust. The first piece is the passive skill tree,
drawn from GGG's official tree export with GGG's own art.

> This product isn't affiliated with or endorsed by Grinding Gear Games in any way.

## Installing

Download `Ariadne-Setup-<version>.exe` from the **Releases** page and run it. It installs for the current user only
(no admin prompt) into `%LOCALAPPDATA%\Programs\Ariadne`, and offers these options:

- **Desktop shortcut** (on by default); a Start Menu entry is always added.
- **Let Claude Code control Ariadne (MCP server)** (on by default): if `claude` is on your PATH it runs
  `claude mcp add --scope user ariadne -- "<install dir>\Ariadne.exe" --mcp`; otherwise it shows that command to run later.
  Claude Code then drives the Ariadne window you have open (or opens one if none is). See `docs/agent-api.md`.
- **Launch Ariadne** on the last page.

Your work is saved automatically: the build, levelling order, Compare target, hidden nodes, filters, open panels,
settings and camera live in `%APPDATA%\Ariadne\session.json` (written about a second after a change, at most three
while you keep changing things, and when you close the app) and come back the next time you open Ariadne, also after a
crash or a reinstall. Window and panel sizes are kept next to it. Use Settings > Start fresh to clear everything.

If the file is ever damaged, the backup from the last good start is used. If two Ariadne windows save different builds,
both are kept: Settings offers to switch to the other one. The search text is never saved.

Uninstall from Windows Settings > Apps. It removes the program, shortcuts and the Claude Code registration, and asks
whether to also delete the downloaded tree data in `%LOCALAPPDATA%\Ariadne`.

To build the installer yourself: `winget install --id JRSoftware.InnoSetup -e --silent`, then
`powershell -File tools/build-installer.ps1` (output: `dist/Ariadne-Setup-<version>.exe`).

To build the Microsoft Store package: `powershell -File tools/build-msix.ps1` (see `docs/microsoft-store.md`).

## Download

Grab `Ariadne-<version>-windows-x64.zip` from the repository's **Releases** page, unzip it and run `Ariadne.exe`.
GGG's tree export has no licence, so it is not shipped: the first launch downloads it from GGG's GitHub (about 8 MB)
into `%LOCALAPPDATA%\Ariadne\tree\<tag>`. Later launches start instantly and work offline. If you are offline on first
launch, the download window shows an error with a Retry button.

The exe is unsigned, so Windows SmartScreen may warn: click **More info → Run anyway**.

## Your character: Gear and Skills tabs

**Import character** (top right) reads a Path of Building 2 code or build link and shows the character's items, jewels and
skill gems in the **Gear** and **Skills** tabs. Its passive tree opens in Compare, or replaces yours if you choose that.

- From [Path of Building 2](https://pathofbuilding.community/) (a free program): open *Import/Export Build*, press
  *Authorize with Path of Exile*, choose your character, press *Passive Tree and Jewels* and *Items and Skills*, then
  *Generate* and *Copy*.
- From poe.ninja: copy the Path of Building code on your character's page.

The tabs are view only. There is no direct sign-in, because GGG is not accepting new apps for its API at the moment.

## Prices for items you want to sell

1. In the **Sell** tab press **Collect items**. In the game, point at each item and press **Ctrl+C** (Ctrl+Alt+C copies more
   detail). Ariadne adds each one to the list.
2. Ask an AI assistant connected to Ariadne, such as Claude Code: "price my items". It reads the list, looks up similar items
   and fills in a suggested price, the prices it found and how sure it is.

Set-up steps and the instructions for the agent are in [docs/price-my-items.md](docs/price-my-items.md).
Ariadne looks up no prices itself and lists nothing for sale. English game client only; "Collect items" works on Windows.

## Tree data

Developers: the app reads GGG's official export from `data/upstream/poe2-skilltree-export` if present (not committed: it has no licence), else from the download cache above.
Get it once with:

```powershell
git clone https://github.com/grindinggear/poe2-skilltree-export.git data/upstream/poe2-skilltree-export
```

Without it the app falls back to a synthetic tree. Research behind the data choices:
`reports/PoE2 passive tree data sources.md`. Work plan: `docs/ROADMAP.md`.

## Run

```powershell
cargo run -p app --release                        # real tree from data/upstream (GGG export)
cargo run -p app --release -- --data <dir>        # GGG export at another path
cargo run -p app --release -- --synthetic         # synthetic tree, ~5000 nodes
cargo run -p app --release -- --rings 12          # ~10500 nodes (stress test)
cargo run -p app --release -- --tree tree.json    # load a tree in our JSON format
cargo run -p app --release -- --dump tree.json    # write the synthetic tree as JSON and exit
cargo test --workspace
cargo clippy --workspace --all-targets
```

Controls: drag to pan; mouse wheel (or pinch, or Ctrl+wheel) to zoom around the cursor. Hovering a node shows its tooltip and a
preview: **cyan** marks the shortest path a left-click would allocate, **red** marks what a right-click would refund.
Left-click allocates along the shortest path; right-click refunds the node and everything that depended on it
(Path of Building style). The top bar has class selection, Reset, Fit, the points spent and a *Continuous repaint*
toggle for benchmarking. Its top-left overlay shows FPS, the whole frame's CPU time, the tree painting time and the
number of visible nodes and edges.

## Architecture

```
crates/
  tree-data/     data model + geometry + loaders (no UI dependencies)
    raw.rs         RawTree: serde model, the format every loader produces
    tree.rs        PassiveTree: dense NodeIdx, positions, adjacency, edge geometry
    geometry.rs    orbit math (x = gx + r·sin a, y = gy − r·cos a), arcs
    loader.rs      TreeSource trait, JsonFileSource, load()
    ggg.rs         GggExportSource: GGG's data.json → RawTree (drops unreleased ascendancy slots)
    synthetic.rs   deterministic generator (rings of multi-orbit groups, class starts)
  planner-core/  Allocation: shortest path (multi-source BFS), refund rules, connectivity
  app/           eframe/egui (wgpu) desktop app
    art.rs         GGG WebP sprite atlases + frame maps → egui textures
    view.rs        camera, R*-tree hit testing and culling, custom painter
    main.rs        CLI, app state, top bar, tooltip, hover preview
```

**Data flow.** A `TreeSource` returns a `RawTree`. `PassiveTree::build` checks it (unknown groups, dangling or
duplicate connections become `warnings`), gives each node a dense index and computes its world position from its group,
orbit radius and orbit slot. It also builds sorted adjacency lists and turns each connection into an `Edge` with a shape:
* an arc on the group circle when both nodes share a group and an orbit;
* an arc of radius `orbit_radii[|orbit|]` when the connection has a non-zero `orbit` hint;
* a straight line otherwise.

The UI and planner only ever use `NodeIdx`. Node hashes (`NodeId`) are only for I/O.

**Rendering.** The app uses immediate-mode egui with a custom painter, so there are no widgets per node:
* nodes go into an `rstar` R*-tree, used for viewport culling and nearest-node hit testing;
* edges keep precomputed world bounding boxes and are culled by a linear scan;
* arcs are sampled into polylines, with the number of segments set by their length on screen;
* hover previews (path and refund) are recomputed only when the hovered node or the allocation changes.

**Pathing rules (planner-core).** Paths cannot go through other classes' start nodes or through ascendancy nodes.
`refund` is strict and fails if it would disconnect anything. `refund_cascade` removes the dependent nodes too, and
`refund_set` previews what would be removed.

### Measured performance (release build, Windows 11, window maximized, everything in view)

| tree | FPS (vsync) | frame CPU | tree painting |
|------|-------------|-----------|---------------|
| synthetic, 5014 nodes / 5851 edges | 142 | ~4.9 ms | ~0.7 ms |
| synthetic, 10506 nodes / 12285 edges | 123 | ~7 ms | ~1.5 ms |

Most of the frame is egui tessellation, not our drawing code. If real art (sprites, group backgrounds) makes this heavy,
the next step is an `egui_wgpu` paint callback with instanced quads (nodes) and a cached edge mesh. That keeps the
same crate layout.

### Why egui + wgpu

egui gives native Windows/macOS/Linux builds and later a WASM web build, with UI widgets for the rest of the planner. It
also allows custom painting with a direct path to raw wgpu for the tree, at no extra cost. Even at 2× the expected node
count, the tree is far within budget with plain egui shapes. No other stack was needed.

## Tree JSON format (canonical)

`serde_json` of `RawTree` (see `crates/tree-data/src/raw.rs`); missing optional fields take defaults:

```json
{
  "version": "0.4.0",
  "constants": { "orbit_radii": [0, 82, 162], "skills_per_orbit": [1, 6, 16], "orbit_angles": [] },
  "classes": [{ "name": "Warrior", "ascendancies": [] }],
  "groups": [{ "id": 1, "x": 0.0, "y": 0.0, "orbits": [0, 2] }],
  "nodes": [{
    "id": 123, "name": "Strength", "icon": null, "stats": ["+8 to Strength"],
    "group": 1, "orbit": 2, "orbit_index": 3,
    "connections": [{ "id": 456, "orbit": 0 }],
    "flags": { "notable": false, "keystone": false, "jewel_socket": false, "attribute": false,
               "ascendancy_start": false, "class_start": null },
    "ascendancy": null
  }]
}
```

`orbit_angles` lists explicit slot angles in radians, one list per orbit. An empty list means the slots are evenly
spaced.

## Next

See `docs/ROADMAP.md`: tree packs per game version, PoB code and `.build` import/export, PoE2 allocation rules
(ascendancy points, weapon sets, attribute choices), search and focus, stats panel, web build.
