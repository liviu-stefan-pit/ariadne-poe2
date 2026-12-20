# PoE2 Planner

A Path of Exile 2 build planner written in Rust. The first piece is a fast, native passive skill tree.

## Run

```powershell
cargo run -p app --release                        # synthetic tree, ~5000 nodes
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
    synthetic.rs   deterministic generator (rings of multi-orbit groups, class starts)
  planner-core/  Allocation: shortest path (multi-source BFS), refund rules, connectivity
  app/           eframe/egui (wgpu) desktop app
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

## TODO: wiring real PoE2 data

- Add a `TreeSource` for the source the data research picks (most likely the Path of Building PoE2 `tree.json` /
  `tree.lua` export, or our own extraction from the game files). It maps that format onto `RawTree`: skill hash → `id`,
  `orbitIndex`, the `isNotable`/`isKeystone`/`isJewelSocket`/class-start/ascendancy fields → `flags`, `stats`, and
  `constants.orbitRadii`/`skillsPerOrbit`.
- Check the orbit angle tables PoE2 really uses. `Constants::poe_style()` copies the PoE1 16- and 40-slot tables, and
  PoE2 has more orbits.
- Check the sign convention of the connection `orbit` curvature hint against the in-game tree (`EdgeShape::arc_through`).
- Ascendancy trees: separate positioning or offset, allocating inside one ascendancy, and the points budget.
- PoE2-specific allocation rules: attribute nodes asking which attribute to take, weapon-set passives, and whether some
  nodes connect only one way.
- Art: node icons, frames, group backgrounds and connector sprites from the game files, using a texture atlas.
- Search, highlighting, build save/load, and PoB build-code import/export.
