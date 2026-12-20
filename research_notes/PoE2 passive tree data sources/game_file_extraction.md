# Extracting the PoE2 Passive Skill Tree from Game Files (data pipeline, as of Dec 2026)

Research date: 2026-12-20. Most findings come from reading the source code of the tools, not from secondary write-ups. Where this file says "observed", the value was checked live on 2026-12-20.

Live values observed on 2026-12-20:
- PoE2 patch version string: `1.0.0.5.3`.
- PoE1 patch version string: `3.30.0.9.2`.
- `_.index.bin` for PoE2 1.0.0.5.3 on the CDN: HTTP 200, 142,300,195 bytes, Last-Modified 16 Dec 2026.
- dat-schema `schema.min.json`: schema version 7, createdAt 2026-12-17, 1,687 tables.

---

## 1. Container format: Content.ggpk vs Steam/Epic "Bundles2", the bundle index, path hashing and Oodle

### Takeaway
Both clients store the real game files in Oodle-compressed `*.bundle.bin` files under `Bundles2/`, located through `Bundles2/_.index.bin`:
- Steam and Epic installs have these as loose files on disk.
- The standalone client wraps the same bundles inside `Content.ggpk`.

File paths are looked up by a 64-bit hash of the lower-cased path:
- **MurmurHash64A with seed `0x1337B33F`** since PoE1 patch 3.21.2. PoE2 uses the same scheme, because the same loaders read PoE2 unchanged.
- FNV1a64 is only the legacy pre-3.21.2 scheme.
- The algorithm can be detected from the root directory's hash.

### Cited Findings
**Container layout**
- LibGGPK3 is split into three libraries:
  - "LibGGPK3: Handles the Content.ggpk".
  - "LibBundle3: Handles the *.bundle.bin files in the Bundles2 directory. For Steam/Epic users".
  - "LibBundledGGPK3: … Handle both Content.ggpk and the bundle files in it. For Standalone-Client users".
  - Latest release v2.7.5, published 2026-03-19.
  - Source: [LibGGPK3 README](https://github.com/aianlinb/LibGGPK3)
- PoB-PoE2's extractor `bun_extract_file.exe` accepts "GGPK_OR_STEAM_DIR". Its documented example uses the path `...\Path of Exile 2\Content.ggpk` — [PoB-PoE2 src/Export/ggpk/README.md](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/dev/src/Export/ggpk/README.md)
- pathofexile-dat uses `BUNDLES_DIR = 'Bundles2'` and loads the index from `'_.index.bin'`. The SteamBundleLoader reads `gameDir/Bundles2/<name>` directly — [poe-dat-viewer lib/src/bundles/load-util.ts and lib/src/cli/bundle-loaders.ts](https://github.com/SnosMe/poe-dat-viewer/tree/master/lib/src)

**Bundle file format** (from the bundle code in [poe-dat-viewer lib/src/bundles/bundle.ts](https://github.com/SnosMe/poe-dat-viewer/blob/master/lib/src/bundles/bundle.ts), which cites the [poe-tool-dev/ggpk.discussion wiki "Bundle-scheme"](https://github.com/poe-tool-dev/ggpk.discussion/wiki/Bundle-scheme))
- Header offsets, all little-endian:
  - Decompressed size: int32 at offset 0.
  - Chunk count: int32 at offset 36.
  - Compression granularity (chunk size): int32 at offset 40.
  - Array of compressed chunk sizes starts at offset 60, one int32 per chunk. The chunk data follows.
- Every chunk decompresses to `granularity` bytes, except the last one, which decompresses to `decompressedSize % granularity`.
- Each chunk is decompressed independently with `Ooz.decompressUnsafe(chunk, size)` from the `ooz-wasm` package. This means a single file can be sliced out of a large bundle without decompressing the whole bundle.

**Bundle header details from LibGGPK3** ([LibBundle3/Bundle.cs](https://github.com/aianlinb/LibGGPK3/blob/main/LibBundle3/Bundle.cs))
- The header is 60 bytes.
- `chunk_size = 256 * 1024` (262144).
- The header contains a 64-bit duplicate of `uncompressed_size` and an Oodle compressor enum field.
- On compressors, the code comment says "Usually Hydra or Mermaid is used for different types of bundles by GGG".
- LibGGPK3 saves with Mermaid by default.

**Index (`_.index.bin`)** — the index is itself a bundle. Its decompressed payload is laid out as follows ([poe-dat-viewer lib/src/bundles/index-bundle.ts](https://github.com/SnosMe/poe-dat-viewer/blob/master/lib/src/bundles/index-bundle.ts)):
- `int32 bundleCount`, then per bundle: `int32 nameLen, name bytes, int32 decompressedSize`.
- `int32 fileCount`, then per file (20 bytes): `u64 pathHash, int32 bundleIndex, int32 offsetInBundle, int32 size`.
- `int32 dirCount`, then per directory (20 bytes): `u64 hash, int32 offset, int32 directSize, int32 recursiveSize`.
- The remainder is the "path reps" blob, which is itself another Oodle bundle.

**File lookup and path reconstruction**
- Lookup: `murmur64a(path.toLowerCase())`, then a search for those 8 bytes in filesInfo. The file is then located in `<bundleName>.bundle.bin` at the stored offset and size — [index-bundle.ts](https://github.com/SnosMe/poe-dat-viewer/blob/master/lib/src/bundles/index-bundle.ts)
- The path reps blob stores compressed path lists as a stream of int32 indices:
  - Index `0` toggles "base mode".
  - In base mode, the strings read are prefixes.
  - Otherwise, `bases[idx-1] + suffix` gives a full path.
  - Source: [index-paths.ts `unpackPaths`](https://github.com/SnosMe/poe-dat-viewer/blob/master/lib/src/bundles/index-paths.ts)

**Path hashing**
- MurmurHash64A with seed `0x1337b33fn` and m = `0xc6a4a7935bd1e995` — [poe-dat-viewer lib/src/utils/murmur2.ts](https://github.com/SnosMe/poe-dat-viewer/blob/master/lib/src/utils/murmur2.ts)
- LibGGPK3's `NameHash` picks the algorithm from the root directory hash ([LibBundle3/Index.cs](https://github.com/aianlinb/LibGGPK3/blob/main/LibBundle3/Index.cs)):
  - `0xF42A94E69CFF42FE` → MurmurHash64A, with the comment "since poe 3.21.2 patch".
  - `0x07E47507B4A92E53` → FNV1a64.
  - The FNV variant lower-cases the path and hashes two trailing `'+'` characters ("filenames end with two '+'").
  - The doc comment says the name "must be lowercased unless it comes from ggpk before patch 3.21.2".

**Oodle decoders**
- zao/ooz is an "Open source Kraken / Mermaid / Selkie / Leviathan / LZNA / Bitknit decompressor". It can also compress Kraken, Mermaid, Selkie and Leviathan, and it can optionally call the official `oo2core_7_win64.dll` ("acquired from the free game Warframe"). Its README warns it is "not fuzz safe". Last push 2026-12-11 — [zao/ooz](https://github.com/zao/ooz)
- PyPoE lists `pyooz` (from PyPI) as a dependency — [Project-Path-of-Exile-Wiki/PyPoE README](https://github.com/Project-Path-of-Exile-Wiki/PyPoE)
- pathofexile-dat uses `ooz-wasm`, a WASM build — [bundle.ts](https://github.com/SnosMe/poe-dat-viewer/blob/master/lib/src/bundles/bundle.ts)
- LibGGPK3 ships its own `LibBundle3/Oodle.cs` wrapper — [LibGGPK3 tree](https://github.com/aianlinb/LibGGPK3)

### Inferences
- PoE2 almost certainly uses MurmurHash64A, the same as PoE1 after 3.21.2:
  - `pathofexile-dat`'s `getFileInfo` only implements murmur64a.
  - Its `toCdnUrl` sends every non-`3.x` version, i.e. PoE2, to the PoE2 CDN.
  - So the same murmur-only code path loads PoE2 files.
  - The FNV1a "++" scheme is only relevant for archives older than 2023.
- A planner should support both hashes defensively by checking the root directory hash, as LibGGPK3 does. This costs little and protects against a future scheme change.
- For a Node or TypeScript planner, `pathofexile-dat` (npm) already implements the index, bundle and WASM-Oodle parts end to end. For C#, LibBundle3 is the mature choice. For Python, PyPoE with pyooz.

### Gaps
- I did not find a primary statement of which Oodle codec (Kraken, Mermaid or Leviathan) GGG uses for which PoE2 bundles. Only LibGGPK3's comment "Hydra or Mermaid" exists. Decoders handle all of them, so this matters little in practice.
- I did not decompress the PoE2 index myself to confirm the root hash value `0xF42A94E69CFF42FE`. The PoE2 murmur use is inferred from the tool code above.

---

## 2. Fetching game files without installing the game (patch CDN and patch-server protocol)

### Takeaway
Yes, the game files can be fetched without an install:
- Ask the patch server for the current CDN base URL with a 2-byte TCP request:
  - PoE2: `patch.pathofexile2.com:13060`.
  - PoE1: `patch.pathofexile.com:12995`.
- Then download individual bundles over plain HTTPS from `https://patch-poe2.poecdn.com/<version>/Bundles2/<name>`.

This is exactly how pathofexile-dat and poe-dat-viewer work. Only the index plus the specific bundles you need are downloaded, not the whole game.

### Cited Findings
**Patch-server protocol** — [poe-tool-dev/poe-patch-update PatchNumFetcher.cs](https://github.com/poe-tool-dev/poe-patch-update/blob/HEAD/src/PoeFetchLatestPatch/PatchNumFetcher.cs)
1. Connect over TCP to `patch.pathofexile.com:12995` and send bytes `{1, 6}`.
2. Read the reply. The byte at offset 34 is a UTF-16 character count, and the UTF-16LE string starting at offset 35 is the CDN URL.
3. The last path segment of that URL is the patch version.

Observed 2026-12-20 with the same protocol:
- `patch.pathofexile.com:12995` → `https://patch.poecdn.com/3.30.0.9.2/`
- `patch.pathofexile2.com:13060` → `https://patch-poe2.poecdn.com/1.0.0.5.3/`
- Port 13060 on the PoE1 host reset the connection.
- These are my own live checks using the protocol from the source above.

**CDN URL rule in code** — [poe-dat-viewer lib/src/bundles/load-util.ts](https://github.com/SnosMe/poe-dat-viewer/blob/master/lib/src/bundles/load-util.ts)
- `toCdnUrl(patchVersion, relPath)` builds `/${patchVersion}/Bundles2/${relPath}`.
- Versions starting with `3.` go to `https://patch.poecdn.com`. All others go to `https://patch-poe2.poecdn.com`.

**Observed index download**
- `https://patch-poe2.poecdn.com/1.0.0.5.3/Bundles2/_.index.bin` returned HTTP 200, Content-Length 142,300,195, Last-Modified Wed, 16 Dec 2026.
- This is my own HEAD request, built from the URL rule above.

**pathofexile-dat CLI** — [poe-dat-viewer lib README](https://github.com/SnosMe/poe-dat-viewer/tree/master/lib); [bundle-loaders.ts](https://github.com/SnosMe/poe-dat-viewer/blob/master/lib/src/cli/bundle-loaders.ts)
- Install with `npm install --global pathofexile-dat`.
- `config.json` fields:
  - `"patch"`: the version to download "from PoE update servers".
  - `"steam"`: a local install directory to use instead.
  - `"files"`: raw files to export. DDS and sprites are exported as PNG, which requires ImageMagick.
  - `"translations"`: which languages to export.
  - `"tables"`: `[{name, columns}]`.
- `CdnBundleLoader` caches downloaded bundles under `<cacheRoot>/<patchVer>/`.

**poe-dat-viewer web app** — [viewer/src/app/patchcdn/cache.ts](https://github.com/SnosMe/poe-dat-viewer/blob/master/viewer/src/app/patchcdn/cache.ts)
- Downloads through a CORS proxy at `https://poe-bundles.snos.workers.dev/<patchVer>/Bundles2/<name>`.
- Caches the bundles with the browser Cache API.
- On fetch failure it shows "You may need to adjust the patch version".

**Latest-version feed**
- poe-tool-dev/latest-patch-version publishes `latest.txt` (PoE1), updated "once a minute" by an Azure function. It read `3.30.0.9.2` on 2026-12-20.
- `latest-poe2.txt` does not exist in that repo (HTTP 404).
- Sources: [poe-tool-dev/latest-patch-version](https://github.com/poe-tool-dev/latest-patch-version); [poe-patch-update](https://github.com/poe-tool-dev/poe-patch-update)

**Official alternative**
- GGG publishes `grindinggear/poe2-skilltree-export`, described as "Exported data for Path of Exile 2's Passive Skill Tree". It contains `data.json` and `assets/`. Last pushed 2026-12-11 — [grindinggear/poe2-skilltree-export](https://github.com/grindinggear/poe2-skilltree-export)
- PoB-PoE2's `passivetree_ggg.lua` builds its tree from that official export ("Copy data.json and the assets folder from https://github.com/grindinggear/poe2-skilltree-export …") — [PoB-PoE2 src/Export/Scripts/passivetree_ggg.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/dev/src/Export/Scripts/passivetree_ggg.lua)

### Inferences
- A minimal "regenerate every patch" pipeline:
  1. Run the TCP query against port 13060 to get the version.
  2. Download `_.index.bin` (~142 MB compressed as of Dec 2026, so cache it per version).
  3. Look up the hashes of the needed paths: the `.datc64` tables, the `.psg`, the `.csd` stat descriptions, `Art/UIImages1.txt`, and the DDS files.
  4. Download only the bundles that contain them.
- The PoE2 patch server is not polled by the public latest-patch-version repo, so a planner must implement the 13060 query itself. Alternatively, it can use the version that poe-dat-viewer exposes.
- GGG's official export is the lowest-risk source for tree geometry. Datamined tables add what the export lacks, such as unreleased or hidden data and full stat IDs.

### Gaps
- I found no official GGG documentation of the patch protocol or the CDN. Everything here is community reverse engineering plus my own observation.
- The `{1, 6}` request and the offset-34 reply format could change without notice.
- I did not verify whether the official export lags game patches, or by how much.

---

## 3. Data tables (.datc64) and which tables define the PoE2 passive tree

### Takeaway
`.datc64` file layout:
- A `u32` row count.
- Fixed-width rows.
- An 8-byte `0xBBBBBBBBBBBBBBBB` marker.
- A variable-data section holding strings and arrays, referenced by offsets.

Row width is derived as `boundary / rowCount`. There is no column header in the file, which is why an external schema is needed.

In PoE2 the tables live under `Data/Balance/*.datc64`. PoB's extractor lists `Data/Balance/PassiveSkills.dat` and reads the `…datc64` file. The core tree tables are PassiveSkillTrees, PassiveSkills, PassiveSkillTreeUIArt, Ascendancy, Characters, PassiveJewelSlots/Radii, PassiveSkillMasteryGroups and the variant and override tables.

### Cited Findings
**datc64 reader** — [poe-dat-viewer lib/src/dat/dat-file.ts](https://github.com/SnosMe/poe-dat-viewer/blob/master/lib/src/dat/dat-file.ts)
- Uses `INT_ROWCOUNT = 4` and `VDATA_MAGIC = [0xbb ×8]`.
- `rowCount = getUint32(0)`.
- The boundary is the first occurrence of the magic whose offset is divisible by rowCount ("findAlignedSequence"). `rowLength = boundary / rowCount`.
- `memsize: 8`, meaning 64-bit pointers and offsets.
- Only `datc64` is supported ("Only datc64 files are supported.").

**PoE2 file paths** — [PoB-PoE2 src/Export/Classes/GGPKData.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/dev/src/Export/Classes/GGPKData.lua)
- The needed-files list includes, among others:
  - `Data/Balance/Stats.dat`
  - `Data/Balance/PassiveSkills.dat`
  - `PassiveSkillVariants`, `PassiveSkillVariantTypes`, `PassiveSkillQuestStaticRewards`, `PassiveSkillStatCategories`
  - `PassiveSkillMasteryGroups`, `PassiveSkillMasteryEffects`
  - `PassiveTreeExpansionJewels`, `PassiveTreeExpansionJewelSizes`, `PassiveTreeExpansionSkills`, `PassiveTreeExpansionSpecialSkills`
  - `PassiveJewelSlots`, `PassiveKeystoneList`, `Ascendancy`, `Characters`
- Each name is opened with `"c64"` appended, i.e. `…/PassiveSkills.datc64`.
- The PoB extractor's README example dumps English tables with the regex `"^Data/\w+\.datc64$"`. This is an older or generic example that conflicts with the `Data/Balance/` paths in the same codebase — [ggpk/README.md](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/dev/src/Export/ggpk/README.md)

**Schema columns** — from [dat-schema schema.min.json](https://github.com/poe-tool-dev/dat-schema/releases/download/latest/schema.min.json), build created 2026-12-17, PoE2 `validFor` entries:
- **PassiveSkillTrees** (25 columns): `Id`, `PassiveSkillGraph:string` (path to the .psg), many unnamed bool and f32 columns, `Name→ClientStrings`, `UIArt→PassiveSkillTreeUIArt`.
- **PassiveSkills** (76 columns), including:
  - `Id`, `Icon_DDSFile`, `Stats[]→Stats`, `Stat1Value`…`Stat7Value`
  - `PassiveSkillGraphId:u16`, `Name`, `Characters[]`
  - `IsKeystone`, `IsNotable`, `IsJewelSocket`, `Ascendancy→Ascendancy`, `IsAscendancyStartingNode`
  - `SkillPointsGranted`, `IsMultipleChoice`/`Option`, `MasteryGroup`, `IsAttribute`
  - `GrantedSkill→SkillGems`, `WeaponPointsGranted`, `IsFree`, `HideConnection`
  - `UnlockedBy[]→PassiveSkills`, `VisibleForAscendancy`, `NodeFrameArt→PassiveSkillTreeNodeFrameArt`
  - `VariantType→PassiveSkillVariantTypes`, `QuestFlag`, `Requirement→ClientStrings`, `GrantedItem→BaseItemTypes`
  - many `null` (unknown) columns
- **PassiveSkillTreeUIArt**: group background Small, Medium and Large (plus Blank variants), `Connection→PassiveSkillTreeConnectionArt`, Passive/Notable/Keystone/Jewel/AscendancyStart/MultipleChoice frames → `PassiveSkillTreeNodeFrameArt`, `Glow`.
- **Ascendancy**: `Id`, `ClassNo`, `Character→Characters`, `CoordinateRect`, `Name`, `FlavourText`, `PassiveTreeImage`, `TreeRegionVector`, `TreeRegionAngle`, `Disabled`, `BaseAscendancy`, `UIArt`.
- **Characters** (68 columns): `BaseStrength/Dexterity/Intelligence`, `PassiveTreeImage`, `SkillTreeBackground`, `StartingPassive→StartingPassiveSkills`, and more.
- **PassiveJewelRadii**: `ID`, `RingOuterRadius`, `RingInnerRadius`, `Radius`.
- **PassiveSkillMasteryGroups**: `MasteryEffects[]`, `MasteryCountStat`, `Art→PassiveSkillTreeMasteryArt`.
- **AlternatePassiveSkills** (Timeless jewels): `AlternateTreeVersion`, `PassiveType[]`, `Stats[]`, `Stat1..6`, `SpawnWeight`, `ConquerorIndex`, `DDSIcon`.
- **WeaponPassiveSkills** (`validFor=3`): `Id`, `Tier`, `Mod→Mods`, `NodeSpawnLocation[]`, `Icon`, `Type`.
- Other PoE2-flagged tree tables:
  - `PassiveSkillTreeConnectionArt`, `PassiveSkillTreeNodeFrameArt`, `PassiveSkillVariants`/`VariantTypes`
  - `ClassPassiveSkillOverrides`, `AscendancyPassiveSkillOverrides`
  - `PassiveJewelSlots`, `PassiveJewelArt`, `PassiveJewelUniqueArt`, `PassiveJewelRadiiArt`
  - `AlternateTreeVersions`, `AlternatePassiveAdditions`, `PassiveSkillOverrides`, `BuildPlannerSkillTrees`
  - `PassiveTreeExpansionJewels` and related tables
- Source for all of the above: [schema.min.json](https://github.com/poe-tool-dev/dat-schema/releases/download/latest/schema.min.json); [dat-schema](https://github.com/poe-tool-dev/dat-schema)

**How PoB walks the tables** — [PoB-PoE2 src/Export/Scripts/passivetree.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/dev/src/Export/Scripts/passivetree.lua)
- `dat("passiveskilltrees"):GetRow("Id","Default")`, then `.PassiveSkillGraph .. ".psg"`.
- For each PSG node: `dat("passiveskills"):GetRow("PassiveSkillNodeId", id)`.
- Ascendancies come from `dat("ascendancy"):GetRowList("Class", character)`.
- Further lookups: `passiveskillqueststaticrewards`, `passiveskilltreenodeframeart`, `passiveskillvariants`, `classpassiveskilloverrides`, `ascendancypassiveskilloverrides`, `passivejewelslots`, `PassiveJewelArt`, `PassiveJewelUniqueArt`, `AlternatePassiveSkills`, `PassiveSkillTreeConnectionArt`.

**Stat descriptions** — [GGPKData.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/dev/src/Export/Classes/GGPKData.lua)
- In PoE2 these live as `.csd` files under `Data/StatDescriptions/`. PoB's regexes are `^Data/StatDescriptions/\w+.csd$` and `^Data/StatDescriptions/specific_skill_stat_descriptions/...csd$`.
- passivetree.lua resolves `ActiveSkill.StatDescription` into a `.csd` path — [passivetree.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/dev/src/Export/Scripts/passivetree.lua)

**dat-schema format** — [dat-schema README](https://github.com/poe-tool-dev/dat-schema); [src/types.ts](https://github.com/poe-tool-dev/dat-schema/blob/main/src/types.ts)
- Schemas are written in GraphQL SDL.
- Scalar types: `bool, string, i16, u16, i32, u32, f32`, plus `rid` and `[_]`.
- Directives: `@ref(column)`, `@unique`, `@localized`, `@file`, `@files`, `@tags`.
- Each commit's CI publishes `releases/download/latest/schema.min.json`.
- `ValidFor` bitmask: `PoE1 = 0x01`, `PoE2 = 0x02`, `Common = 0x03`. `SCHEMA_VERSION = 7`.
- Columns carry an `until` field, and the column types include `foreignrow`, `row` and `enumrow`.

### Inferences
- Many table names exist twice in the schema, once for PoE1 and once for PoE2, with different columns. A PoE2 exporter must filter on `validFor & 2`.
- Column naming can differ between the community schema and PoB's own spec. For example, the schema calls the node id `PassiveSkillGraphId:u16`, while PoB uses `PassiveSkillNodeId`. Match nodes from the .psg to `PassiveSkills` through this column, not through the row index.
- PassiveSkills has around 20+ unnamed columns. If a tree feature depends on one of them, expect to identify it manually in poe-dat-viewer after a patch.
- `.datc64` stores row references as 64-bit or 128-bit values and strings as UTF-16 offsets into the variable section. Reading these through the schema with an existing reader (pathofexile-dat, PyPoE, LibGGPK3's DAT support) is much safer than hand-rolling a parser.

### Gaps
- I did not confirm whether PoE2 places localised copies of the tables in `Data/<Language>/` the way PoE1 does. pathofexile-dat's `translations` option implies language folders exist, but I did not verify PoE2's exact path.
- I did not verify byte-level details of the `.csd` stat-description format: whether it is UTF-16LE text like PoE1's `.txt` or compiled/binary. PoB parses it through its `statdesc.lua`, which I did not read in detail.
- The exact column semantics of the unnamed PassiveSkillTrees columns (the f32 values are possibly zoom or orbit constants) are unknown.

---

## 4. The PassiveSkillGraph (.psg) binary layout

### Takeaway
PoB-PoE2 parses PSG version 3. All values are little-endian. Node positions are derived from `group (x, y)` plus `orbit radius[orbit]` at `angle[orbitIndex]`. PoB hard-codes the orbit radii and the special angle tables.

PSG v3 layout as parsed by PoB:
- `u16 version (=3)`
- 11 skipped bytes
- `i32 rootCount`, then `u64[rootCount]` (class start node ids)
- `i32 groupCount`
- Each group: `f32 x, f32 y, u32 flags, u32 unk1, u8 unk2, i32 nodeCount`
- Each node: `u32 id, u32 orbit, u32 orbitIndex, i32 connCount`
- Each connection: `u32 targetId, i32 radius` (curvature)

### Cited Findings
**PSG parsing in PoB** — [PoB-PoE2 passivetree.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/dev/src/Export/Scripts/passivetree.lua)
- Reads `getUint16` as the version, with "only support version 3 for now". It then calls `f:read(11)`.
- Then `passivesCount = getInt`, followed by `getLong` (8 bytes) per entry into `psg.passives`. These are later looked up as class or start nodes ("Generating classes… for i, classId in ipairs(psg.passives)").
- Then `groupCount`. Per group: `x=getFloat, y=getFloat, flags=getInt, unk1=getInt, unk2=1 byte`, then `passiveCount`.
- Per passive: `id, radius, position = getInt ×3` and `connectionCount`. Per connection: `{id=getInt, radius=getInt}`.
- Exported as `orbit = passive.radius` and `orbitIndex = passive.position`. Connections are exported with `orbit = connection.radius`.

**Orbit geometry in PoB** — [passivetree.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/dev/src/Export/Scripts/passivetree.lua)
- Hard-coded constants: `orbitRadii = {0, 82, 162, 335, 493, 662, 846, 251, 1080, 1322}` and `PSSCentreInnerRadius = 130`.
- `skillsPerOrbit` is computed from the maximum orbitIndex seen, rounded up to a multiple of 12.
- `CalcOrbitAngles` uses fixed non-uniform angle tables for 16 nodes (0, 30, 45, 60, 90 … 330) and 40 nodes (10° steps plus 45° multiples). Other node counts are evenly spaced.
- Ascendancy nodes are re-positioned using `Ascendancy.distanceTree` and the class start angle.

**Node type and art resolution** — [passivetree.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/dev/src/Export/Scripts/passivetree.lua)
- Uses `IsKeystone`, `IsNotable`, `IsJewelSocket` and the frame art tables.
- Frame names: `PSSkillFrame`, `NotableFrameAllocated`, `KeystoneFrameAllocated`, `JewelFrameAllocated`, and others.

### Inferences
- The PSG gives only topology and placement: group centres, orbit slots and edges with curvature. Everything else (names, stats, flags, icons) comes from the dat tables, joined on node id.
- The angle tables and radii are not in the PSG, at least not where PoB found them. They may change between game versions, so verify after each major patch. One way is to diff your output against GGG's official `data.json`, which includes orbit constants in PoE1-style exports.
- The 11 skipped header bytes and the group `flags`, `unk1` and `unk2` fields are undocumented. A version bump beyond 3 will break PoB's parser and likely yours.

### Gaps
- I found no independent community write-up (for example on poewiki or ggpk.discussion) documenting the PoE2 PSG v3 header bytes or the group flags. PoB's code is the only source I verified.
- I could not confirm the meaning of the 8-byte "passives" root list beyond PoB's use of it as class start ids.

---

## 5. Sprites and icons (DDS, UIImages, sprite sheets)

### Takeaway
Node icons are DDS paths stored in `PassiveSkills.Icon_DDSFile`. Frames, group backgrounds and the ascendancy art are named UI images, resolved through `Art/UIImages1.txt` to DDS textures. Exporters then pack these textures into sprite sheets:
- PoB uses its own DDS packer plus nvtt for PNG conversion and a GIMP batch script for the connection lines.
- pathofexile-dat converts DDS and sprites to PNG via ImageMagick.

### Cited Findings
**PoB's asset pipeline** — [passivetree.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/dev/src/Export/Scripts/passivetree.lua)
- Extracts `{psgFile, "art/uiimages1.txt"}` and parses UI images.
- Looks up entries such as `Art/2DArt/UIImages/InGame/PassiveSkillScreenAscendancyMiddle`, `…PassiveSkillScreenStartNodeBackgroundInactive` and the `…JewelCircle1/2` variants.
- Also uses direct DDS paths such as `art/textures/interface/2d/2dart/uiimages/ingame/passivetree/passivetreemaincircleactive2.dds`.
- Builds sheets named "group-background", "ascendancy-background", "legion", "oils" and "mastery-active-effect" via `calculateDDSPack`, with an optional `use4kIfPossible`.
- Calls `nvtt.ExportDDSToPng` for the line textures and `gimpBatch.extract_lines_from_image` with `Tree/GimpBatch/extract_lines.scm`.
- Asset generation is off by default (`generateAssets = false`).
- Quest-reward passives "have no icon of their own". Their icon comes from `PassiveSkillQuestStaticRewards.Icon` through UIImages.

**pathofexile-dat** — [poe-dat-viewer lib README](https://github.com/SnosMe/poe-dat-viewer/tree/master/lib); [lib/src/sprites/layout-parser.ts in tree](https://github.com/SnosMe/poe-dat-viewer/tree/master/lib/src)
- The `"files"` export converts sprite and `.dds` images to PNG and "requires ImageMagick".
- Has a sprite layout parser (`sprites/layout-parser.ts`).

**Official export** — [grindinggear/poe2-skilltree-export](https://github.com/grindinggear/poe2-skilltree-export)
- GGG's export ships a ready-made `assets/` folder.
- PoB's GGG-based script lists the expected asset JSON files: `frame.json`, `background.json`, `skills.json`, `mastery-effect-active.json` and `group-background.json` — [passivetree_ggg.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/dev/src/Export/Scripts/passivetree_ggg.lua)

### Inferences
- The simplest correct art pipeline:
  1. Use GGG's `assets/` for frames, backgrounds and sheets.
  2. Datamine only new or changed node icons (`Icon_DDSFile`).
  3. Convert them with a DDS decoder: BC1, BC3 and BC7 are typical. Use ImageMagick, texconv or nvtt.
- Some PoE2 DDS textures may themselves be compressed or wrapped. If a decoder fails, check whether the tool strips a header first.

### Gaps
- I did not verify the DDS pixel formats used by PoE2 or whether PoE2 DDS files carry an extra wrapper header. In PoE1, some exporters handle a `*` reference/redirect prefix. I could not confirm this for PoE2.
- I did not confirm the exact `UIImages1.txt` line format beyond PoB using it as a name → `{path, coords}` map.

---

## 6. Community tools and schemas: status and PoE2 support

### Takeaway
State of the community tooling as of Dec 2026:
- **poe-tool-dev/dat-schema** is the shared source of truth. It is PoE2-aware through `validFor` and was rebuilt on 2026-12-17.
- **pathofexile-dat / poe-dat-viewer** (SnosMe): JS, reads from the CDN or a Steam install, supports PoE2.
- **LibGGPK3** (C#): handles GGPK, bundles and Oodle.
- **PyPoE (wiki fork)**: Python, pyooz, uses dat-schema.
- **RePoE-fork**: built on PyPoE plus dat-schema. Its README is PoE1-focused.
- **PoB-PoE2's own exporter**: Lua, uses `bun_extract_file.exe`. It is the only tool found with a full `.psg` → tree pipeline.

### Cited Findings
- **dat-schema:**
  - Described as a "Source of truth schema for dat files". It has 506 commits and an MIT license.
  - CI publishes `schema.min.json`, which carries a `ValidFor` bitmask (PoE1 = 1, PoE2 = 2, Common = 3).
  - Sources: [dat-schema](https://github.com/poe-tool-dev/dat-schema); [types.ts](https://github.com/poe-tool-dev/dat-schema/blob/main/src/types.ts)
- **pathofexile-dat:**
  - Has both a library and a CLI.
  - Exports tables defined by dat-schema names and columns.
  - Picks the CDN by major version (3.x → PoE1, other → PoE2).
  - Source: [poe-dat-viewer/lib](https://github.com/SnosMe/poe-dat-viewer/tree/master/lib)
- **RePoE-fork:**
  - "For the actual GGPK parsing, PyPoE is used, with a specification generated from the schema provided by poe-tool-dev".
  - Hosts exports on gh-pages.
  - "File formats are not final, they may change at any time".
  - Source: [repoe-fork/repoe-fork](https://github.com/repoe-fork/repoe-fork)
- **PyPoE wiki fork:**
  - Its README notes the "GUI code: UI will be reworked for bundle support and is not functional at the moment".
  - Depends on pyooz.
  - Source: [Project-Path-of-Exile-Wiki/PyPoE](https://github.com/Project-Path-of-Exile-Wiki/PyPoE)
- **LibGGPK3 notice:**
  - "Unauthorized modification, redistribution, or commercial use without open-source is prohibited".
  - "Updates do not guarantee forward compatibility".
  - "VisualGGPK3 is not yet completed".
  - Source: [LibGGPK3](https://github.com/aianlinb/LibGGPK3)
- **PoB-PoE2 exporter:**
  - Contents of `src/Export`:
    - `Classes/`: `Dat64File.lua`, `DatFile.lua`, `GGPKData.lua`, and others.
    - `Scripts/`: `passivetree.lua`, `passivetree_ggg.lua`, `statdesc.lua`, `statLookups.lua`, `buildplanner.lua`, `legionPassives.lua`, `assets.lua`, and others.
    - `spec.lua`: PoB's own column spec.
    - `ggpk/README.md`
  - Extraction runs `bun_extract_file.exe extract-files [--regex] <ggpk|steam dir> . <list>`.
  - Source: [PoB-PoE2 src/Export](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/tree/dev/src/Export); [GGPKData.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/dev/src/Export/Classes/GGPKData.lua)
- **ooz:**
  - The fork at zao/ooz is active (pushed 2026-12-11). Other copies are stale (2019 and 2024 pushes).
  - Source: [zao/ooz](https://github.com/zao/ooz)

### Inferences
- For a TypeScript planner, the shortest path is:
  1. Download data with `pathofexile-dat` from the PoE2 CDN.
  2. Apply `schema.min.json` filtered to `validFor & 2`.
  3. Port PoB's ~60-line PSG parser.
  4. Port PoB's orbit constants.
  5. Cross-check the output against `grindinggear/poe2-skilltree-export/data.json`.
- PoB keeps its own `spec.lua` rather than consuming dat-schema directly. After a patch, the two can briefly disagree, so check both.

### Gaps
- I did not verify PoE2-specific output (for example a PoE2 data folder) in RePoE-fork's hosted exports.
- I did not confirm poe2db.tw's pipeline. It is closed source, and I found no primary description of it.
- I did not look at VisualGGPK2/3 UI support for PoE2 beyond the README note.

---

## 7. Pitfalls and legal/ToS considerations

### Takeaway
The main risks are breakage every patch:
- Schema column shifts and new unnamed columns.
- PSG version bumps.
- Hard-coded orbit constants.
- `.csd` stat-description parsing.
- A large, versioned index download.

On the legal side, GGG's developer docs prohibit tools that "interact with the game or its files" while running alongside it, and reverse engineering of undocumented API endpoints. They point developers to official "Data Exports", which include GGG's own PoE2 skill tree export. Offline datamining of downloaded patch files is widespread (PoB, poedb, the wiki) but is not explicitly sanctioned.

### Cited Findings
- GGG developer docs on tools and data ([pathofexile.com/developer/docs](https://www.pathofexile.com/developer/docs)):
  - Executable tools that interact with the game or its files are described as "strictly against our Terms of Use".
  - Only resources in the API Reference or Data Exports are supported.
  - Reverse-engineering endpoints outside the documentation is prohibited (ToU section 7i).
  - Game IP cannot be used for commercial revenue.
  - Tools must display a notice that they are not affiliated with or endorsed by GGG.
- GGG's official PoE2 tree export exists and points to the OAuth documentation — [grindinggear/poe2-skilltree-export](https://github.com/grindinggear/poe2-skilltree-export)
- Schema instability:
  - dat-schema columns carry an `until` field, and its `SCHEMA_VERSION` is "incremented only when breaking changes are made" — [types.ts](https://github.com/poe-tool-dev/dat-schema/blob/main/src/types.ts)
  - RePoE warns that its formats "may change at any time, e.g. when the format of files in the GGPK changes" — [repoe-fork](https://github.com/repoe-fork/repoe-fork)
- Version check: PoB rejects any PSG version other than 3 ("only support version 3 for now") — [passivetree.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/dev/src/Export/Scripts/passivetree.lua)
- Stats output: PoB writes `missingStats.txt` for nodes whose stats it could not describe, a sign that stat-description coverage is imperfect — [passivetree.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/dev/src/Export/Scripts/passivetree.lua)
- Cache invalidation: poe-dat-viewer clears cached bundles from other patch versions, because bundles are version-scoped — [cache.ts](https://github.com/SnosMe/poe-dat-viewer/blob/master/viewer/src/app/patchcdn/cache.ts)

### Inferences
- Recommended per-patch guardrails:
  - Pin the schema build by `createdAt` and record the patch version in every export.
  - Assert the row width matches the schema's computed width, and fail loudly otherwise.
  - Assert the PSG version is 3.
  - Diff node counts, group counts and edge counts against the previous patch and against GGG's `data.json`.
  - Keep an "unknown stat" report like PoB's `missingStats.txt`.
- Legal posture: GGG's official export is the safest primary source. If you datamine, do it offline from the public CDN, do not redistribute raw game assets commercially, and show GGG's non-affiliation notice. This is a judgement call, not legal advice.

### Gaps
- I found no explicit GGG statement allowing or forbidding offline parsing of CDN-downloaded patch files. The developer-docs language targets tools that interact with the running game and undocumented endpoints.
- I did not read the full Terms of Use text (section 7i) directly.
