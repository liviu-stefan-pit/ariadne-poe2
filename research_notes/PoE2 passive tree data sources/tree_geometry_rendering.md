# PoE2 Passive Tree: Geometry, Rendering, and Allocation Rules (as of 20 Dec 2026)

Method note: Most findings come from reading the source code and data files directly, not from secondary write-ups.
- **Path of Building PoE2 (PoB2):** shallow clone of `PathOfBuildingCommunity/PathOfBuilding-PoE2`, HEAD `fe64d19f40608af7595d4a737441c7651aa33e2f` (committed 2026-12-20). Its latest tree version is `1_0`.
- **GGG's official export:** `grindinggear/poe2-skilltree-export`, tag `1.0.0` (commit `73854d1`, "1.0.0 preview", 2026-12-11). Its tags are 0.4.0, 0.5.0, 0.5.1, 0.5.2, 0.5.5 and 1.0.0.
- **Verification:** numbers below were computed with node.js scripts against those two files.
- **Not readable:** poe2wiki.net returned an Anubis bot-block page, so no wiki page could be read.

Source shorthand used below:
- PoB-Tree = https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTree.lua
- PoB-View = https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTreeView.lua
- PoB-Spec = https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveSpec.lua
- PoB-TreeJSON = https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/TreeData/1_0/tree.json
- GGG-Export = https://github.com/grindinggear/poe2-skilltree-export/tree/1.0.0 (data.json plus assets/*.json and *.webp)

## Layout math: groups, orbits, radii, angles, node positions

### Takeaway
PoE2 uses 10 orbits with radii `[0, 82, 162, 335, 493, 662, 846, 251, 1080, 1322]` and node counts per orbit `[1, 12, 24, 24, 72, 72, 72, 24, 72, 144]`. Angles are evenly spaced; the PoE1 special 16/40-node angle tables do not apply to PoE2. A node sits at `x = gx + r·sin(θ)`, `y = gy − r·cos(θ)`, with θ measured clockwise from "up" and y pointing down. GGG's 1.0.0 export now includes precomputed `x`/`y` on every node, so an app can use those directly and treat the formula as a cross-check.

### Cited Findings
- **PoB2 constants.** `tree.json` (1_0) `constants`:
  - `skillsPerOrbit = [1,12,24,24,72,72,72,24,72,144]`
  - `orbitRadii = [0,82,162,335,493,662,846,251,1080,1322]`
  - `PSSCentreInnerRadius = 130`
  - `characterAttributes {Strength:0, Dexterity:1, Intelligence:2}`
  - `classes {StrDexIntClass:0, StrClass:1, DexClass:2, IntClass:3, StrDexClass:4, StrIntClass:5, DexIntClass:6}`
  - `orbitAnglesByOrbit`: one array of radians per orbit, length = skillsPerOrbit + 1 (the last entry is 2π). Orbit 2 runs 0°, 15°, 30° … 360°, i.e. uniform steps. — [PoB-TreeJSON](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/TreeData/1_0/tree.json)
- **Note on orbit 7.** Orbit 7 has radius 251, which is smaller than orbit 3. The orbit order is therefore not monotonic by radius. — [PoB-TreeJSON](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/TreeData/1_0/tree.json)
- **PoB2 position code** (`ProcessNode`):
  `node.angle = orbitAnglesByOrbit[o+1][oidx+1]; r = orbitRadii[o+1]*scaleImage; node.x = group.x*scaleImage + sin(angle)*r; node.y = group.y*scaleImage − cos(angle)*r`. `scaleImage = 1` (a commented-out value of 0.3835 remains in the file). — [PoB-Tree](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTree.lua)
- **Legacy `CalcOrbitAngles`.** PoB2 still contains the PoE1 helper `CalcOrbitAngles`: 16 nodes → `{0,30,45,60,90,120,135,150,180,210,225,240,270,300,315,330}`, 40 nodes → every 10° plus 45°/135°/225°/315°, anything else → `360·i/n`. It cites the PoE1 skilltree-export README. The PoE2 data has no 16- or 40-node orbits, and PoB2 reads `orbitAnglesByOrbit` from the data instead. — [PoB-Tree](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTree.lua)
- **GGG 1.0.0 `data.json` top level:** `tree, classes, groups, nodes, skillOverrides, jewelSlots, min_x, min_y, max_x, max_y`. There is no `constants` block, so the orbit radii are not published there.
  - Bounds: min_x −22597, min_y −18720, max_x 21814, max_y 20053.
  - 5,593 node entries, including a synthetic `root` whose `out` lists the six class-start nodes.
  - 2,046 groups shaped `{x, y, orbits[], nodes[]}`, keyed by string id.
  - Every node has `x`, `y`, `group`, `orbit`, `orbitIndex`, `out[]`, `in[]`.
  — [GGG-Export](https://github.com/grindinggear/poe2-skilltree-export/tree/1.0.0)
- **PoB2 `tree.json` bounds differ.** min_x −24085.8, max_x 24441.9, min_y −24497.7, max_y 24694.9. PoB sets its view size to `min(max_x−min_x, max_y−min_y)·1.1`. — [PoB-TreeJSON](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/TreeData/1_0/tree.json); [PoB-Tree](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTree.lua)
- **My cross-check.** I applied the uniform-angle formula with PoB's radii to all 5,592 real nodes in GGG 1.0.0. Every node matched GGG's `x`/`y` within 7.1 units (max error 7.087), and most were within 1–2. — computed from [GGG-Export](https://github.com/grindinggear/poe2-skilltree-export/tree/1.0.0)
- **Node counts per orbit (GGG 1.0.0):** o0 1663, o1 158, o2 1176, o3 691, o4 421, o5 191, o6 266, o7 924, o8 48, o9 55. — computed from [GGG-Export](https://github.com/grindinggear/poe2-skilltree-export/tree/1.0.0)
- **View transform in PoB2.** `zoom = 1.2^zoomLevel` (default zoomLevel 3). `scale = min(vpW, vpH) / tree.size · zoom`. `screen = tree·scale + (zoomX + vp.x + vpW/2)`. Pan is clamped to ±viewport·zoom·2/3. — [PoB-View](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTreeView.lua)

### Inferences
- The simplest correct approach is to render from GGG's `x`/`y`. Keep the radii only for drawing arcs and for computing orbit positions of synthetic nodes.
- The 2–7 unit gaps between the formula and GGG's coordinates are probably rounding, or GGG radii that differ slightly from PoB's constants. They are not visible at normal zoom.

### Gaps
- GGG's PoE2 export does not publish the orbit radii or skills-per-orbit values. PoB2 has them, but I did not trace where PoB2's export script gets them; likely the game files (GGPK).
- I could not access poe2wiki.net to cross-check.

## Connections: straight lines vs. arcs, connector art, special cases

### Takeaway
An edge is drawn as an arc when the two nodes share a group and an orbit. It is also drawn as an arc when the data supplies an explicit arc (GGG `connections[].orbit > 0` with an arc centre `orbitX`/`orbitY`). Otherwise it is a straight textured quad. Edges are not drawn when they touch a class-start node, cross between the main tree and an ascendancy (or between two ascendancies), touch a group-centre "OnlyImage"/mastery node, or touch a node flagged `isHideConnection`/`hideConnection`.

### Cited Findings
- **Edge data in GGG.** Adjacency is `out[]`/`in[]`: 6,606 directed `out` edges. Treat the graph as undirected. — computed from [GGG-Export](https://github.com/grindinggear/poe2-skilltree-export/tree/1.0.0)
- **Explicit arcs in GGG.** 2,227 entries in `connections[]` have the form `{to, orbit, orbitX, orbitY}`.
  - 1,991 have `orbit > 0`. Of those, 1,572 join different groups or orbits and 419 join nodes on the same group and orbit.
  - 236 have `orbit: 0`. These appear to force a straight line: GGG node 144 lists `{to:"26598", orbit:0}`, and PoB2 encodes the same edge as `orbit: 2147483647`.
  — computed from [GGG-Export](https://github.com/grindinggear/poe2-skilltree-export/tree/1.0.0) and [PoB-TreeJSON](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/TreeData/1_0/tree.json)
- **What GGG's `connections.orbit` measures.** It is not a node-orbit index. The measured distance from each node to `(orbitX, orbitY)` per GGG orbit value is:

  | GGG connection orbit | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 |
  |---|---|---|---|---|---|---|---|---|
  | Distance to arc centre | 164 | 334 | 488 | 657 | 839 | 250 | 1076 | 1320 |

  These are roughly PoB radii[2..9]. PoB2's converted data stores the same edge as a signed orbit one higher: GGG node 16 → 41619 is `orbit 6`, while PoB has `orbit 7`. GGG node 74 → 24475 is `orbit 8`, while PoB has `−9`. — computed from [GGG-Export](https://github.com/grindinggear/poe2-skilltree-export/tree/1.0.0); [PoB-TreeJSON](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/TreeData/1_0/tree.json)
- **Explicit-arc algorithm in PoB2** (`BuildConnector`, when `connection.orbit ≠ 0` and `orbitRadii[|orbit|+1]` exists):
  1. `r = orbitRadii[|orbit|+1]`.
  2. If the chord length `dist < 2r`: `perp = sqrt(r² − dist²/4)·sign(orbit)`, `cx = x1 + dx/2 + perp·dy/dist`, `cy = y1 + dy/2 − perp·dx/dist`.
  3. Take the angles of both nodes around (cx, cy) and use the shorter arc.
  4. Draw the arc. If it is longer than 90°, split it into two mirrored arcs.
  5. If the chord is too long for that radius, or the orbit value is not a valid index (e.g. INT_MAX), fall back to a straight line.
  — [PoB-Tree](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTree.lua)
- **Implicit same-orbit arc in PoB2.** When `node1.g == node2.g and node1.o == node2.o and connection.orbit == 0`, the arc is centred on the group centre with radius `orbitRadii[o+1]`. The sweep runs from the smaller node angle, and the arc goes the short way (`2π − Δ` if Δ ≥ π). — [PoB-Tree](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTree.lua)
- **Arc drawing (`BuildArc`).** The arc texture covers a 90° quarter-circle and is mapped onto a kite-shaped quad.
  - `clipAngle = π/4 − arcAngle/2` and `p = 1 − max(tan(clipAngle), 0)`. Both ends are clipped symmetrically, and the start angle is shifted by `−clipAngle`.
  - Vertices: `(cx,cy)`, `(cx+oX + (s·sinθ − oX)·p, …)`, `(cx+oX, cy+oY)`, `(cx+oX + (s·cosθ − oX)·p, …)`, where `oX, oY = s·√2·(sin(θ+π/4), −cos(θ+π/4))` and `s` = texture width for that state.
  - UVs: `(1,1), (0,p), (0,0), (p,0)`.
  - For arcs over 90°, each half is drawn separately. The second, mirrored quad swaps vertices 2 and 4 and is offset by arcAngle, so the two halves meet at 75% of the span.
  — [PoB-Tree](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTree.lua)
- **Straight-line quad.** Half-width = `art.height·0.5`. Corners are node1 ± normal and node2 ± normal. The U coordinate repeats as `dist / art.width`, so the texture tiles along the line. — [PoB-Tree](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTree.lua)
- **Edges PoB2 skips** when building connectors:
  - either node is `OnlyImage` (group-centre art or mastery);
  - self-links;
  - `node.ascendancyName ≠ other.ascendancyName`, i.e. no line between the main tree and an ascendancy, or between ascendancies;
  - either node has `classesStart`.
  At draw time it also skips edges where either node has `isHideConnection`. — [PoB-Tree](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTree.lua); [PoB-View](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTreeView.lua)
- **Connector art.** `connectionArt = {default: "Character", ascendancy: "CharacterAscendancy"}`. Some nodes override it with their own `connectionArt` (225 nodes; "CharacterPlanned" assets also exist).
  - Asset keys follow `<art><LineConnector|Orbit1..Orbit9><Normal|Intermediate|Active>`, e.g. `CharacterOrbit3Active`.
  - These map to PNGs `Character_orbit_normal0..9.png`, `..._intermediate0..9`, `..._intermediateactive0..9`. Index 0 is the straight line, and OrbitN uses png index 10−N (e.g. Orbit1 → `..._9.png`).
  — [PoB-TreeJSON](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/TreeData/1_0/tree.json)
- **Line states in PoB2:**
  - **Active:** both nodes allocated, with compatible weapon-set modes.
  - **Intermediate:** both ends lie on the hovered path, or the edge joins an allocated node to a path node.
  - **Normal:** everything else.
  Lines are tinted `WEAPONSET1/2/3` colours for weapon-set allocations and 0.75 grey for non-selected ascendancies. When comparing specs, green means added and red means removed. — [PoB-View](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTreeView.lua)
- **GGG `line.json` atlas** (717×2215, `scale "0.5"`): `line:LineConnector{Active,Normal,Intermediate}` (717×17 strips) and `line:Orbit1..9{Active,Normal,Intermediate}`. Orbit frames are squares: Orbit1 52px, 2 92, 3 178, 4 257, 5 342, 6 429, 7 135, 8 554, 9 674. Also `line:PSLineDeco` and `line:PSLineDecoHighlighted`. — [GGG-Export assets/line.json](https://github.com/grindinggear/poe2-skilltree-export/blob/1.0.0/assets/line.json)

### Inferences
- The orbit-frame sizes match the arc radii (e.g. Orbit9 674px at scale 0.5 ≈ 1320–1348 tree units). Draw each arc sprite as a quarter-circle with its corner at the arc centre.
- GGG `connections[].orbit = k` appears equivalent to PoB `|orbit| = k+1`. Arc radius ≈ radii[k+1], minus about 2–6 units.
- The side of the chord the arc bulges toward is given implicitly by `orbitX`/`orbitY` in GGG data, and by the sign of `orbit` in PoB data.
- Implicit same-orbit arcs (in `out` but with no `connections` entry) should use the group centre.

### Gaps
- I found no GGG documentation of the `connections`/`orbitX`/`orbitY` semantics; everything above was inferred from the numbers. The ~4-unit radius offset is unexplained.

## Node types, class starts, ascendancies, jewels, points

### Takeaway
PoE2 1.0 has 12 class slots: 10 playable classes plus Marauder and Templar placeholders. They share 6 start nodes in pairs. Node kinds include small, notable, keystone, jewel socket, generic attribute (+5 to any attribute, chosen per node), mastery/group-art, ascendancy start/small/notable, multiple-choice variants, weapon-set-only, free, and quest-reward nodes.

### Cited Findings
- **GGG 1.0.0 node flag counts:**

  | Flag | Count |
  |---|---|
  | `isNotable` | 1,326 (1,066 outside ascendancies, per PoB data) |
  | `isKeystone` | 38 |
  | `isJewelSocket` | 67 |
  | `jewelSlots` list | 68 ids |
  | `isGenericAttribute` | 305 |
  | `isMastery` | 435 (PoB: `isOnlyImage` 434) |
  | `isAscendancyStart` | 36 |
  | `ascendancyId` | 676 nodes |
  | `isMultipleChoiceVariant` | 15 |
  | `isMultipleChoice` | 1 |
  | `isFree` | 10 |
  | `hideConnection` | 19 |
  | `unlockConstraint` | 225 |
  | `grantedSkill` | 65 |
  | `keystonesInRadius` | 1,084 |
  | `classStartIndex` | 6 |
  | `isBlighted` | 23 |
  | `recipe` (oil anoint recipe) | 960 |
  | `grantedPassivePoints` | 5 |
  | `weaponPassivePointsGranted` / `passivePointsGranted` | 2 |
  — computed from [GGG-Export](https://github.com/grindinggear/poe2-skilltree-export/tree/1.0.0)
- **Class order and start pairs.** GGG `classes[]` order: Marauder, Witch, Ranger, Duelist, Shadow, Templar, Warrior, Sorceress, Huntress, Mercenary, Monk, Druid. PoB2 integerIds: Witch 1, Ranger 2, Duelist 3, Shadow 4, Warrior 6, Sorceress 7, Huntress 8, Mercenary 9, Monk 10, Druid 11. Marauder and Templar have empty ascendancy lists in GGG and are absent from PoB's class list. The six start nodes are:

  | Start node | Classes |
  |---|---|
  | 44683 | Shadow/Monk |
  | 47175 | Marauder/Warrior |
  | 50459 | Ranger/Huntress |
  | 50986 | Duelist/Mercenary |
  | 54447 | Witch/Sorceress |
  | 61525 | Templar/Druid |
  — [GGG-Export](https://github.com/grindinggear/poe2-skilltree-export/tree/1.0.0); [PoB-TreeJSON](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/TreeData/1_0/tree.json)
- **Base attributes** (str/dex/int): Warrior 15/7/7; Ranger and Huntress 7/15/7; Witch and Sorceress 7/7/15; Duelist and Mercenary 11/11/7; Druid 11/7/11; Shadow and Monk 7/11/11. — [PoB-TreeJSON](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/TreeData/1_0/tree.json)
- **Per-class node swaps near shared starts.** GGG `classes[].overridePairs` maps a base node id to a `skillOverrides` entry; Warrior has 32 pairs and Witch 23. `skillOverrides` holds the replacement name, icon and stats (e.g. `duelist_class_start14_` "Melee Damage"). — [GGG-Export](https://github.com/grindinggear/poe2-skilltree-export/tree/1.0.0)
- **Ascendancies (GGG ids):**

  | Class | Ascendancies |
  |---|---|
  | Witch | Witch1 Infernalist, Witch2 Blood Mage, Witch3 Lich, Witch3b Abyssal Lich |
  | Ranger | Ranger1 Deadeye, Ranger3 Pathfinder (Ranger2 = null) |
  | Duelist | Duelist1 Master at Arms, Duelist2 Knight |
  | Shadow | Shadow1 Assassin, Shadow2 Infiltrator |
  | Warrior | Warrior1 Titan, Warrior2 Warbringer, Warrior3 Smith of Kitava |
  | Sorceress | Sorceress1 Stormweaver, Sorceress2 Chronomancer, Sorceress3 Disciple of Varashta |
  | Huntress | Huntress1 Amazon, Huntress2 Spirit Walker, Huntress3 Ritualist |
  | Mercenary | Mercenary1 Tactician, Mercenary2 Witchhunter, Mercenary3 Gemling Legionnaire |
  | Monk | Monk1 Martial Artist, Monk2 Invoker, Monk3 Acolyte of Chayula |
  | Druid | Druid1 Oracle, Druid2 Shaman |

  Each ascendancy has `offsetX`/`offsetY` (e.g. ±1153.55/±666, or 0/±1332) and a flavour-text rect. — [GGG-Export](https://github.com/grindinggear/poe2-skilltree-export/tree/1.0.0)
- **Ascendancy placement.** Ascendancy nodes carry absolute coordinates far from the centre; e.g. the Acolyte of Chayula start, node 74, is at (18232, −5305) on orbit 9. The ascendancy-start node's `in[]` is the class start node (74 has in = 44683). PoB draws each ascendancy's 1500×1500 background at `ascendancy.background.x/y`, e.g. Deadeye at (15587.7, 1637.5). The selected ascendancy is drawn at full brightness and the others at 50% grey. — [GGG-Export](https://github.com/grindinggear/poe2-skilltree-export/tree/1.0.0); [PoB-View](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTreeView.lua)
- **Attribute nodes.** In GGG data these show "+5 to any Attribute". In PoB2 they are `isAttribute` with `options` Strength (+5 Str), Dexterity (+5 Dex) and Intelligence (+5 Int), each with its own id and icon (`plusstrength/plusdexterity/plusintelligence`). Some ascendancies add more options (e.g. a Pathfinder "Damage" option). The chosen option is stored as a hash override. — [GGG-Export](https://github.com/grindinggear/poe2-skilltree-export/tree/1.0.0); [PoB-TreeJSON](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/TreeData/1_0/tree.json)
- **Notable special cases:**
  - Witchhunter "Weapon Master" (node 8272): `weaponPassivePointsGranted: 100`, `passivePointsGranted: -100`, "100 Passive Skill Points become Weapon Set Skill Points".
  - Oracle "Passive Point" nodes: `grantedPassivePoints: 1`.
  - Master at Arms "Weapon Mastery" notables: `isOnlyWeaponSet`, `isFreeAllocate`, `isHideConnection` in PoB.
  - Quest-reward nodes (19 in PoB, e.g. "Uhtred's Boon", +10 Spirit): `isQuestReward`/`isFreeAllocate`.
  — [GGG-Export](https://github.com/grindinggear/poe2-skilltree-export/tree/1.0.0); [PoB-TreeJSON](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/TreeData/1_0/tree.json)
- **Jewel radii in PoB2** (version "0_1", still used for 1_0). Values are in game units, multiplied by game constant `PassiveTreeJewelDistanceMultiplier = 0.84` to get tree units.
  - Small 1000, Medium 1150, Large 1300, Very Large 1500.
  - Variable rings (inner–outer): 650–950, 800–1100, 950–1250, 1100–1400, 1250–1550, 1400–1700, 1650–1950, 1800–2100.
  - "Increased" Time-Lost radii (+40%, from Disciple of Varashta "Baryanic Leylines"): 1400, 1610, 1820, 2100.
  A node is in radius if `inner²·0.84² ≤ d² ≤ outer²·0.84²`. Mastery/OnlyImage nodes, proxies and the socket itself are excluded. — [PoB Data.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Modules/Data.lua); [PoB Misc.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Data/Misc.lua); [PoB-Tree](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTree.lua)
- **Other socket rules in PoB2.** Sockets named "Charm Socket" get no radius, nor do sockets with `noRadius` or `containJewelSocket`. Keystones also get precomputed `nodesInRadius`. — [PoB-Tree](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTree.lua)
- **Point totals in PoB2:**
  - Max normal passives: `usedMax = 99 + maxWeaponSets + ExtraPoints`. `maxWeaponSets` = the last act's questPoints = 24.
  - Quest-point progression by act: level 1 → 0, 16 → 4, 33 → 8, 46 → 12, 54 → 16, 61 → 20, 65 → 24.
  - Ascendancy max 8; secondary ascendancy max 8.
  - Weapon-set cap = 24 + `PassivePointsToWeaponSetPoints`.
  - Weapon-set nodes count toward the normal budget only once: total used minus (sum of all sets − the most-used set).
  — [PoB Build.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Modules/Build.lua)
- **Weapon-set points from secondary sources.** Up to 24 Weapon Set Passive Skill Points are gained through the campaign. Two ascendancy points come from each Ascension Trial difficulty, up to 8. — [Maxroll](https://maxroll.gg/poe2/resources/poe-2-passive-tree-and-dual-specialization) (updated 11 Dec 2026 for 1.0); [GamesRadar](https://gamesradar.com/games/action-rpg/path-of-exile-2-ascendencies-ascendency-points) (search snippet only)
- **Third weapon set.** PoB2 supports one when the active item set has `weaponSet == 3` or the modDB has the `AdditionalWeaponSet` flag. GGG's API `specialisations` keys are `set1`, `set2`, `set3`. — [PoB ItemsTab.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/ItemsTab.lua); [GGG API reference](https://www.pathofexile.com/developer/docs/reference)
- **1.0 release (11 Dec 2026).** It added the Duelist and Shadow classes and overhauled the tree. One secondary source says nearly all increased critical chance was removed from the tree and that a free passive reset is expected. — [keengamer](https://www.keengamer.com/articles/guides/path-of-exile-2-poe-2-1-0-patch-notes-all-major-changes/); [player.one](https://www.player.one/ath-exile-2-update-10-nerfs-critical-strike-builds-gives-players-free-passive-skill-reset-164739) (secondary sources; I did not read the official patch notes)

### Inferences
- Total regular points at level 100 with all quests done is 99 (one per level from 2 to 100) + 24 = 123. This is derived from PoB's formula; no primary source states it.
- Weapon-set points behave as a parallel budget of 24 per set, overlapping the regular pool.
- `Ranger2`, `Duelist3`, `Shadow3` and `Druid3` have null names, which suggests unreleased ascendancy slots.

### Gaps
- No primary GGG source for the total point count, the quest list, or gold respec costs. The wiki was blocked; Maxroll only says the gold cost scales with level and node depth.
- I did not read the official 1.0 patch notes. Anoint/oil details: 960 nodes carry `recipe` arrays of 3 oil names (e.g. Paranoia, Greed, Isolation) and PoB has an `oils_108_108` sheet, but I did not research anoint rules.

## Allocation rules: connectivity, refunds, pathfinding, weapon sets, attributes

### Takeaway
PoB2 allocates by running a multi-source BFS from every allocated node that the current weapon-set mode can use. The path ends at the target. Rules prevent crossing ascendancy boundaries or class starts and respect `unlockConstraint`. Deallocating a node removes it and every node that depends on it, i.e. every node no longer connected to a start. Keystones, jewel sockets and ascendancy nodes are always global and never belong to a weapon set.

### Cited Findings
- **`GetAllocationPath(target, allocMode)`:**
  1. Seed the queue with all allocated nodes where `CanPathThroughAllocMode` holds: node mode 0, or (allocMode > 0 and node mode == allocMode).
  2. Run BFS over `node.linked`.
  3. Skip neighbours whose `unlockConstraint.nodes` are not all allocated.
  4. Skip hidden variants.
  5. Never enter `ClassStart` or `AscendClassStart`.
  6. Never move from a Mastery node.
  7. Require `node.ascendancyName == other.ascendancyName`, except on the first hop from a root into a non-ascendancy node.
  8. In weapon-set mode, never route through an unallocated Keystone or Socket.
  9. The path is rebuilt backwards via `prev[]`; `path.root` is the allocated anchor.
  — [PoB-Spec](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveSpec.lua)
- **`AllocNode`.** Does nothing if the node has no path. Refuses `isOnlyWeaponSet` nodes when allocMode == 0. Each path node gets `allocMode = 0` if it is an ascendancy node (unless only-weapon-set), Keystone, Socket or containJewelSocket; otherwise it gets the current mode. Attribute nodes on the path are set to the last chosen attribute index (default 1 = Strength). Multiple-choice variants default to option 1. — [PoB-Spec](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveSpec.lua)
- **Refund and connectivity.** `DeallocNode` deallocates `node.depends`, clearing attribute and variant overrides, then rebuilds all depends and paths. `FindStartFromNode` does a DFS through allocated, mode-compatible nodes to reach a `ClassStart`/`AscendClassStart`. When pathing out of an ascendancy it un-visits outside nodes. — [PoB-Spec](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveSpec.lua)
- **Point counting (`CountAllocNodes`).** Excludes ClassStart, AscendClassStart and `isFreeAllocate` nodes. Ascendancy nodes (except `isMultipleChoiceOption`) count toward the ascendancy budget. Nodes are counted per `allocMode` 1/2/3 for weapon sets. — [PoB-Spec](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveSpec.lua)
- **UI in PoB2.** Allocation mode is cycled 0..weaponSetCount by a hotkey. Ctrl+Shift+LMB/RMB/MMB allocates straight into weapon set 1/2/3. Global nodes can't be allocated while in a weapon-set mode, and can't be deallocated from a weapon-set mode. — [PoB-View](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTreeView.lua)
- **In-game behaviour (secondary source).** Weapon-set allocation needs Weapon Set Point Maximum > 0, unallocated skill points, and a selected set. Refunds cost gold at The Hooded One (Act 1) and later Doryani in the hideout, and scale with level and node depth. Refunding attribute nodes costs 50% less. — [Maxroll](https://maxroll.gg/poe2/resources/poe-2-passive-tree-and-dual-specialization)

### Inferences
- A planner can treat the tree as an undirected graph (the union of `out` and `in`) and run BFS from the allocated set to find the shortest path. Weapon-set graphs are separate overlays on the global allocation.
- To remove a node, recompute what is still reachable from the start and drop everything unreachable. This is equivalent to PoB's depends approach.

### Gaps
- The exact in-game refund gold formula and the order of refunds were not found.

## Art: frames, group/background art, sprite sheets, asset sources

### Takeaway
GGG's 1.0.0 export ships WebP atlases with TexturePacker-style JSON. Frame keys are `category:Name`, each with `frame {x,y,w,h}`, and every atlas has `meta.scale "0.5"`, meaning the images are half resolution. PoB2 instead uses BC1/BC7 `.dds.zst` sheets at several zooms, keyed through `ddsCoords`, plus PNG line textures.

### Cited Findings
- **GGG atlases (1.0.0):**
  - `skills.webp` (1176×1606) and `skills-disabled.webp`. Categories: `normalActive` 246 icons at 34px, `notableActive` 532 at 49px, `keystoneActive` 38 at 68px. Keys look like `normalActive:Art/2DArt/SkillIcons/...png`.
  - `frame.webp` (603×571). Keys: `frame:{PSSkillFrame, PSSkillFrameHighlighted, PSSkillFrameActive}`, `Notable/Keystone/Jewel/BlightedNotable/Oracle/OracleNotable/AscendancyNormal/AscendancyNotable/AscendancyMultichoice Frame{Unallocated,CanAllocate,Allocated}`, `JewelSocketAlt{Normal,CanAllocate,Active}`, `JewelSocketClusterAlt…{Small,Medium,Large}`, `AscendancyStartNode`.
  - `group-background.webp` (4000×2000): `startNode:MainCircle` and `MainCircleActive`, 2000×2000 each.
  - `background-<class>.webp` (3000×3000): `class<Name>:Class0..3`, four 1500×1500 ascendancy backgrounds.
  - `background.webp`: `background:Background2`, a 128px tile.
  - `jewel-radius.webp`: `jewelRadius:JewelCircle1`, `JewelCircle1Inverse`, and Vaal/Karui/Maraketh/Templar/EternalEmpire/Kalguur `JewelCircle1/2` (281px, Time-Lost/timeless styles), plus `DruidOracleAscendancy1..3` (512px).
  - Also `jewel.webp`, `mastery-effect-active.webp`, `mastery-effect-disabled.webp`.
  — [GGG-Export](https://github.com/grindinggear/poe2-skilltree-export/tree/1.0.0)
- **PoB2 `nodeOverlay` frames by type:**

  | Type | Allocated | Can allocate (path) | Unallocated |
  |---|---|---|---|
  | Normal | PSSkillFrameActive | PSSkillFrameHighlighted | PSSkillFrame |
  | Notable | NotableFrameAllocated | NotableFrameCanAllocate | NotableFrameUnallocated |
  | Keystone | KeystoneFrameAllocated | KeystoneFrameCanAllocate | KeystoneFrameUnallocated |
  | Socket | JewelFrameAllocated | JewelFrameCanAllocate | JewelFrameUnallocated |

  Ascendancy nodes carry their own `nodeOverlay`, e.g. `<Asc>FrameSmall{Normal,CanAllocate,Allocated}` and `<Asc>FrameLarge…`. — [PoB-TreeJSON](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/TreeData/1_0/tree.json)
- **PoB2 draw sizes (`GetNodeTargetSize`, tree units, icon / frame):**

  | Node type | Icon | Frame overlay | Effect |
  |---|---|---|---|
  | Normal | 37 | 54 | — |
  | Notable | 54 | 80 | 380 |
  | Keystone | 82 | 120 | 380 |
  | Socket | 76 | 76 | — |
  | Ascendancy notable | 54 | 100 | — |
  | Ascendancy small | 37 | 80 | — |
  | Ascendancy start | — | 50 | — |
  | Quest reward | 72 | 80 (plus a 46 number) | — |
  | OnlyImage (group-centre art) | 380 | — | — |
  — [PoB-Tree](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTree.lua)
- **PoB2 draw order:**
  1. Class background (or the ascendancy image), then `BGTreeActive` rotated toward the class start node (`angle = π/2 + atan2(start − bgCentre)`), then `BGTree` (from `ascendancy-background_4008_4008`).
  2. All ascendancy backgrounds, the current one full-bright and the rest at 50% grey.
  3. Group backgrounds.
  4. Connectors.
  5. Nodes: effect, then icon (half-grey if unallocated), then frame by state. Mastery `activeEffectImage` is drawn at 15% alpha.
  Node state is `alloc` if allocated or hovered, `path` if on the hover path, else `unalloc`. — [PoB-View](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveTreeView.lua)
- **PoB2 1_0 asset files.** `skills_{64,128,168,172,176}` and `skills-disabled_*` (BC1/BC7 `.dds.zst`); `group-background_*` (frames, PSGroupBackground1, GoldenNumber, bonusbg quest frames, `AscendancyMiddle`, `PSStartNodeBackgroundInactive` 526px); `jewel-sockets_160_164`; `legion_*` (timeless); `mastery-active-effect_784_776`; `oils_108_108`; `ascendancy-background_1500_1500` (`Classes<Name>`) and `_4008_4008` (`BGTree`, `BGTreeActive`). PoB2's 1_0 `tree.json` groups carry no `background` field; the group-centre art comes from 434 `isOnlyImage` nodes. — [PoB-TreeJSON](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/TreeData/1_0/tree.json)

### Inferences
- `meta.scale 0.5` means GGG atlas pixels are half of tree units. For example, a 34px small icon at scale 0.5 is about 68 tree units in the web viewer; PoB uses 37 for small-node icons, so choose one convention and keep to it.
- Icons are looked up by `node.icon` path within each category.

### Gaps
- I did not check how the official pathofexile.com PoE2 web viewer composes these atlases, or whether it has zoom-level variants like PoE1's `skillSprites[zoom]`. The GGG PoE2 export has a single scale.

## Import/export formats: PoB codes, URLs, build sites, official API, in-game .build

### Takeaway
There are four main formats to support:
- **PoB2 build code:** base64url of zlib-deflated XML.
- **Tree URL:** PoB2 still reuses the PoE1 binary format (version 6). I found no official PoE2 passive-tree URL.
- **Official OAuth API:** `GET /character/poe2/<name>`, which returns `passives.hashes` plus `specialisations.set1/2/3` and `skill_overrides`.
- **In-game BuildPlanner `.build` JSON:** passives keyed by string `id`, with `weapon_set`.

### Cited Findings
- **PoB2 build code.** `base64(Deflate(xml))` with `+`→`-` and `/`→`_`; import reverses this.
  - XML `Spec` stores the class, the ascendancy, a tree URL, `WeaponSet1..3 nodes="id,id"` elements, and `AttributeOverride strNodes/dexNodes/intNodes`.
  - Supported sites: Maxroll `maxroll.gg/poe2/pob/<id>` (API `maxroll.gg/poe2/api/pob`), pob.codes, pobb.in, poe.ninja `poe.ninja/poe2/pob/<id>` (raw `poe.ninja/poe2/pob/raw/<id>`), poe2db.tw, pastebin, rentry. The protocol handler is `pob2://`.
  — [PoB ImportTab.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/ImportTab.lua); [PoB BuildSiteTools.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Modules/BuildSiteTools.lua); [PoB-Spec](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveSpec.lua)
- **Tree URL bytes (PoB2 `EncodeURL`/`DecodeURL`).** base64url of:
  1. `[0,0,0,6]`: 4-byte big-endian version.
  2. classId byte.
  3. `(secondaryAsc << 2) | ascId` byte.
  4. nodeCount byte, then 2-byte big-endian ids (sorted, starts excluded, ids < 65536, max 255).
  5. clusterCount byte plus ids.
  6. masteryCount byte plus 4-byte (effect, node) pairs.
  It is prefixed with `https://www.pathofexile.com/passive-skill-tree/`, a PoE1 URL. Weapon sets and attribute choices are not encoded in the URL, only in the XML. — [PoB-Spec](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PassiveSpec.lua)
- **Official API.**
  - Endpoint: `GET https://api.pathofexile.com/character[/<realm>]/<name>` with realm `poe2`; scope `account:characters`.
  - `Character.passives` fields: `hashes` (uint[]); `specialisations` (PoE2 only; dict with keys `set1`, `set2`, `set3`); `skill_overrides` (dict of PassiveNode keyed by node id); `jewel_data`; `quest_stats` (PoE2 only; passives granted via quests). `hashes_ex`, `mastery_effects` and `alternate_ascendancy` are PoE1 only.
  - PoB2's OAuth: authorize at `pathofexile.com/oauth/authorize` with `client_id=pob`, PKCE S256 and a localhost redirect; scopes `account:profile account:leagues account:characters account:trade`.
  - PoB2 import: weapon-set nodes from `specialisations.setN` are appended to `hashes` with `allocMode = N`. Attribute choices come from `skill_overrides[id].name` (Strength/Dexterity/Intelligence).
  — [GGG API reference](https://www.pathofexile.com/developer/docs/reference); [PoB PoEAPI.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/PoEAPI.lua); [PoB ImportTab.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Classes/ImportTab.lua)
- **In-game BuildPlanner `.build`** (version 1, "Experimental", PoE2 only). It is a JSON `Build` object in `Documents/My Games/Path of Exile 2/BuildPlanner`, watched by the game, and builds can be uploaded or subscribed via pathofexile2.com.
  - Root: `name` (required), `author`, `link`, `description`, `ascendancy` (e.g. `"Warrior1"`), `passives`, `skills`, `inventory_slots`.
  - Each passive is either a string or `{id (PassiveSkills id, e.g. "strength89"), level_interval, weapon_set (0–2), additional_text}`.
  - The official doc says `weapon_set` is "0 to 2"; PoB2 writes `weapon_set = node.allocMode` (0 = global, 1/2/3 = sets). These may conflict.
  — [GGG game docs](https://www.pathofexile.com/developer/docs/game); [PoB BuildExportPoE2.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Modules/BuildExportPoE2.lua)
- **PoB2 `.build` export details.** The attribute choice is exported only as hover text, `additional_text: "Allocate Strength"`, because "the game id identifies the node, not its selected attribute". Import maps `passive.id` → node via `stringId`. When the class is ambiguous (shared start), PoB2 infers it from the tree. — [PoB BuildExportPoE2.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/fe64d19f40608af7595d4a737441c7651aa33e2f/src/Modules/BuildExportPoE2.lua)
- **poe.ninja** has published a "PoE2 Build Planner Export" prototype post. — [poe.ninja](https://poe.ninja/posts/poe2-build-planner-prototype) (search result only, not read)

### Inferences
- Use numeric `skill` hashes for API/PoB interop and `stringId`/`id` for `.build` files. Both are present in GGG data (`id` + `skill`).
- The `weapon_set` index base (0–2 vs PoB's 1–3) needs a test against the game before relying on it.

### Gaps
- I found no official PoE2 passive-tree share URL. Maxroll's and poe.ninja's native (non-PoB) tree formats were not examined.
