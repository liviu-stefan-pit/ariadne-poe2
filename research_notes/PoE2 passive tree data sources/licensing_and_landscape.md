# Licensing, Data Sources and Competitive Landscape for a Third-Party PoE2 Build Planner (Rust desktop) — as of 2026-12-20

Not legal advice. These notes report what the documents say, with short quotes. Research ran on 2026-12-20, about 16 tool calls in total. Reddit threads were not reachable through search, so the community-sentiment evidence is thin (see the Gaps sections).

## 1. GGG Terms of Use, developer docs, API terms and trademark rules

### Takeaway
GGG officially publishes a **PoE2 passive skill tree export** (`grindinggear/poe2-skilltree-export`), described as the sanctioned exception to its "no in-game data outside supported APIs" rule. That repo has **no LICENSE file**, so redistribution rights are implied, not granted. The ToU licence covers "personal and non-commercial use" and bars reproducing or distributing materials and reverse engineering. The developer docs **discourage executable apps**, require a disclaimer of non-affiliation, and as of today **OAuth app registration is closed**.

### Cited Findings
- **Official data exports.** GGG says: "We do not officially provide access to any in-game data outside of our supported APIs." It then names the passive trees as the exception. PoE2 tree: github.com/grindinggear/poe2-skilltree-export. PoE1 equivalents: `skilltree-export` and `atlastree-export`. No licence or usage terms are stated on the docs page. — [GGG Data Exports](https://www.pathofexile.com/developer/docs/data)
- **poe2-skilltree-export repo.** It contains `assets/`, `README.md` and `data.json` on the `main` branch (9 commits, no releases). The README only describes it as "Exported data for Path of Exile 2's Passive Skill Tree" and points to the OAuth docs. **No LICENSE file is visible.** — [GitHub: grindinggear/poe2-skilltree-export](https://github.com/grindinggear/poe2-skilltree-export)
- `grindinggear/skilltree-export/blob/master/LICENSE` returned 404, so the PoE1 export has no LICENSE file at that path either. I could not confirm a PoE1 licence. — [GitHub (404)](https://github.com/grindinggear/skilltree-export/blob/master/LICENSE)
- **Developer docs policy on third-party apps:**
  - Websites are the lowest-risk option. Executable apps are allowed but discouraged, and must use a *public* OAuth client if they call the API.
  - Apps that interact with the game client or its files violate the ToU, and the docs say this leads to account termination.
  - GGG may revoke API access at its discretion. It generally does not let its IP generate commercial revenue, and prohibits copying assets to make other games.
  - Quote: "the safest kind of application for our players is a website that interacts with our API."
  - Source: [GGG Developer Docs](https://www.pathofexile.com/developer/docs)
- **Trademark and branding rules in the dev docs.** Projects must not appear developed or authorized by GGG, and must not use logos in ways that imitate official platforms. Public apps should display: "This product isn't affiliated with or endorsed by Grinding Gear Games in any way." — [GGG Developer Docs](https://www.pathofexile.com/developer/docs)
- **OAuth registration.** Currently closed: "We are currently unable to process new applications." Credentials must not be embedded in code or distributed binaries. Register one application per product. The required User-Agent format is `OAuth {clientId}/{version} (contact: {contact})`. — [GGG Developer Docs](https://www.pathofexile.com/developer/docs)
- **Rate limits.** These are dynamic and published via the `X-Rate-Limit-Policy`, `X-Rate-Limit-Rules`, `X-Rate-Limit-{rule}` and `X-Rate-Limit-{rule}-State` headers. A 429 response includes `Retry-After`. Excessive 4xx responses also count against you, and "Exceeding these limits frequently will result in your application access being revoked." — [GGG Developer Docs](https://www.pathofexile.com/developer/docs)
- **Supported resources only.** "We can only support resources defined in our API Reference or listed in our Data Exports." Reverse-engineering internal endpoints violates the ToU. — [GGG Developer Docs](https://www.pathofexile.com/developer/docs)
- **PoE2 character API.**
  - Scope `account:characters`. Endpoints: `GET /character/poe2` and `GET /character/poe2/<name>`.
  - Returns "equipment, inventory, and passive skill information."
  - The Character object includes `passives.hashes` and `skill_overrides`. PoE2-specific fields: `skills`, `specialisations` (`set1` to `set3`, i.e. weapon-set passives) and `quest_stats` (quest-granted passives).
  - The docs note "There are currently limited APIs that return PoE2 game information."
  - The reference also documents the PoE2 passive-tree URL format (version 7).
  - Source: [GGG API Reference](https://www.pathofexile.com/developer/docs/reference)
- **ToU clauses** (cover PoE and PoE2):
  - Cl. 6: licence is "for your own personal and non-commercial use".
  - Cl. 7.1: no "Adapt, reproduce, store, distribute, print, display, publish or create derivative works".
  - Cl. 7.2: no modifying the client "or its data" via third-party tools.
  - Cl. 7.6: no "data gathering and extraction tools" against the Website.
  - Cl. 7.9: no reverse engineering of Website, Materials or Services.
  - Cl. 24: no use of GGG logos or trade marks in links without approval.
  - Source: [GGG Terms of Use](https://www.pathofexile.com/legal/terms-of-use-and-privacy-policy)
- I found no dedicated GGG "fan content" or "third-party tool" policy page in search. The developer docs are the operative guidance. — [search results incl. GGG ToU](https://www.pathofexile.com/legal/terms-of-use-and-privacy-policy)

### Inferences
- **Lowest-risk data:** the official `poe2-skilltree-export` (`data.json` plus `assets/`). GGG publishes it for exactly this purpose. Still, with no LICENSE, redistribution is "tolerated by intent," not explicitly licensed. Safer options:
  - download it at runtime or first launch from GitHub instead of vendoring it into the binary or repo, or
  - vendor it with clear attribution and the non-affiliation disclaimer.
- Data **mined from the GGPK** (gems, mods, items, icons) technically sits in tension with ToU 7.1, 7.2 and 7.9. The whole ecosystem (PoB, poe2db, poe.ninja, RePoE) does it openly and is tolerated. Practical guidance:
  - stay non-commercial or low-key commercial,
  - never touch the game client or its process,
  - never redistribute art in bulk outside planner use,
  - include the disclaimer,
  - avoid GGG logos and avoid "Path of Exile" as the leading product name (e.g., "X — a planner for Path of Exile 2" rather than "Path of Exile 2 Planner").
- A desktop app should not depend on OAuth character import while registration is closed. Alternatives:
  - import via PoB codes, the PoE2 tree URL (v7) or `.build` files, or
  - reuse an existing public client only if allowed. **Do not embed a client secret.**
- Monetization (paid app, ads) is the biggest legal risk factor given "generally does not allow its IP to generate commercial revenue."

### Gaps
- I couldn't see the contents of the `assets/` folder in `poe2-skilltree-export`, or the `data.json` schema version and last-update date. Check them via `git clone`.
- I found no explicit GGG statement on redistributing icons or art in third-party tools.
- I couldn't confirm whether new OAuth registrations reopen after the 1.0 launch.

## 2. Licenses of community data (PoB-PoE2, dat-schema, RePoE fork, poe2db)

### Takeaway
PoB-PoE2's *code* is MIT, but its LICENSE says nothing about the GGG-derived data and art it bundles. Those remain GGG IP, and MIT does not relicense them. dat-schema is MIT, which makes it safe to use for a Rust GGPK/bundle reader. RePoE-fork publishes PoE2 1.0 JSON (gems, mods, base items, stat translations, uniques, trees) with no data licence statement.

### Cited Findings
- **PathOfBuilding-PoE2 licence.**
  - MIT, "Copyright (c) 2016 David Gowor".
  - Bundles third-party components: LuaJIT (MIT), base64.lua (LGPL), Liberation fonts (OFL), Bitstream Vera, libsodium (ISC), re2 (BSD), abseil (Apache 2.0) and others.
  - **No statement about GGG data, art or assets.**
  - Sources: [PoB-PoE2 LICENSE.md](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/dev/LICENSE.md); [PoB-PoE2 repo](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2)
- PoB-PoE2 README says it "supports all skills and support gems, and most passives and item modifiers". Unsupported modifiers show in red. Repo stats: about 2.4k stars and 149 open issues. — [PoB-PoE2 repo](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2)
- **poe-tool-dev/dat-schema.**
  - MIT. "Source of truth schema for dat files."
  - GraphQL-syntax schema, with each commit exported to JSON via GitHub releases.
  - Directives: `@ref`, `@unique`, `@localized`, `@file`, `@files`, `@tags`.
  - About 506 commits.
  - The README doesn't spell out PoE2 coverage (it is widely used for PoE2, but that wasn't verified here).
  - Source: [GitHub: dat-schema](https://github.com/poe-tool-dev/dat-schema)
- **RePoE fork, PoE2 build.**
  - Hosted at repoe-fork.github.io/poe2, at game version "1.0.0.5.3".
  - Files: `skill_gems.json`, `mods.json`, `mods_by_base.json`, `base_items.json`, `stat_translations/`, `uniques.json`, `passive_skill_trees/`, plus `.min.json` variants.
  - No explicit data licence. Only a "copyleft © 2014 Florian Sesser" notice for the bundled tree tool.
  - Source: [RePoE PoE2](https://repoe-fork.github.io/poe2/)
- **RePoE parsing pipeline.** Uses PyPoE with a spec generated from the poe-tool-dev schema. The active fork is lvlvllvlvllvlvl/RePoE. The original brather1ng/RePoE is stale (last push Sept 2022). — [GitHub: lvlvllvlvllvlvl/RePoE](https://github.com/lvlvllvlvllvlvl/RePoE); [awesome.ecosyste.ms](https://awesome.ecosyste.ms/projects/github.com%2Fbrather1ng%2FRePoE)

### Inferences
- **Vendoring PoB-PoE2's Lua code or logic** (e.g., porting its calc modules to Rust) is fine under MIT with attribution: keep the copyright notice.
- **Vendoring PoB's `Data/` files and tree art** inherits the GGG-IP question, not MIT protection.
- **Avoid copying LGPL `base64.lua`.** It's irrelevant in Rust anyway.
- **Best pipeline for a Rust app:**
  1. Official tree export.
  2. Your own GGPK/bundle extraction using the dat-schema JSON (MIT), or RePoE-fork PoE2 JSON fetched at runtime.
  3. Ship no art in the repo. Download it on first run, or extract it from the user's local install read-only.
- **Reading local game files** may itself be risky: the dev docs say apps that "interact with the game or its files" violate the ToU. This most likely targets runtime interaction or modification, but it is ambiguous. Downloading community-extracted data is less ambiguous for the user.
- **poe2db is not an open data source.** Treat it as reference only and don't scrape it (no licence found; its ToS was not reviewed).

### Gaps
- I did not review the poe2db.tw terms of service.
- I didn't verify the LICENSE file in the RePoE-fork GitHub repo.
- I didn't confirm whether the PoB-PoE2 tree data is a verbatim copy of GGG's `poe2-skilltree-export`.

## 3. Competitive landscape (PoB-PoE2, Maxroll, Mobalytics, poe.ninja, poe2db, others)

### Takeaway
PoB-PoE2 is the dominant offline calculator and ships fast: 1.0 tree support on launch day (Dec 11, 2026), with further releases on Dec 14 and Dec 20. GGG's own in-game Build Planner, driven by `.build` JSON files, has existed since 0.5 (May 2026), and PoB now imports and exports `.build`. Web tools (Maxroll planner, poe.ninja, Mobalytics) cover planning, sharing and meta browsing. The likely niches for a native Rust app:
- startup and render speed, and a smooth tree on large or high-DPI screens,
- first-class `.build` authoring with level-interval progression (in-game editing is "not supported"),
- leveling-path and respec diffing,
- an offline-first, lightweight tree-only planner.

### Cited Findings
- **PoB-PoE2 release cadence (Dec 2026):**

  | Version | Date | Key changes |
  |---|---|---|
  | 0.24.0 | Dec 8 | PoE2 BuildPlanner (`.build`) export; trader switched to the Currency Exchange API |
  | 0.25.0 | Dec 11 | 1.0 passive tree, third weapon set, Arcane Archery keystone; Trarthan Ingenuity only partial; trigger support; pob.codes sharing |
  | 0.26.0 | Dec 14 | 1.0 bases, mods and skills; new keystones; Knight and Master at Arms ascendancy wording |
  | 0.27.0 | Dec 20 | Quest nodes moved onto the tree; 1.0 uniques; up to 6 charm slots; `.build` file import |

  The previous release, 0.23.1, was on Jul 28, which suggests bursts around content patches. — [PoB-PoE2 Releases](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/releases)
- **PoB/Maxroll interop friction.** Import from Maxroll failed with a 500 error unless the build had its PoB link field filled. A recent third-party tracker issue notes PoB2 uses a different Maxroll fetch address than the planner endpoint. — [PoB-PoE2 #548](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/issues/548); [PoB-PoE2 #794](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/issues/794); [poebuildtracker #17](https://github.com/danhquach/poebuildtracker/issues/17)
- **Maxroll PoE2 Planner.** Web based, with a passive tree tool plus a Maxroll build database and public community builds. The alpha was announced Dec 2024. — [Maxroll announcement](https://maxroll.gg/poe2/news/announcing-the-maxroll-poe2planner-alpha); [Maxroll community builds](https://maxroll.gg/poe2/news/maxroll-and-community-builds-added-to-the-poe2planner)
- **poe.ninja PoE2.** Passive tree heatmaps from ladder characters, tree sharing and locking, a tree version history post (0.5), and an earlier "Build Planner Export (Early Prototype)" post. — [poe.ninja/poe2](https://poe.ninja/poe2); [poe.ninja tree history](https://poe.ninja/posts/poe2-tree-version-history); [poe.ninja build planner prototype](https://poe.ninja/posts/poe2-build-planner-prototype)
- **Mobalytics.** Build guides and profiles already on the "real 1.0 passive tree", plus a guide on build files. — [Mobalytics 1.0 build](https://mobalytics.gg/poe-2/profile/p4wnyhof/builds/1-0-explosive-bleed-master-at-arms-duelist); [Mobalytics build files](https://mobalytics.gg/poe-2/guides/build-files)
- **poe2db.tw.** A database and wiki with a tools list. It supports `poe2db.tw/pob/` import and share links. — [poe2db Tools](https://poe2db.tw/tr/Tools)
- **Other web planners exist,** e.g. RankedBoost PoE2 Build Planner and poe2builds. — [RankedBoost](https://rankedboost.com/path-of-exile-2/build-planner/); [Product Hunt poe2builds](https://www.producthunt.com/p/poe2builds)
- **GGG in-game Build Planner** (launched with 0.5, May 29, 2026):
  - Reads `*.build` JSON files from `Documents/My Games/Path of Exile 2/BuildPlanner`, or builds subscribed on pathofexile2.com.
  - Format "Version 1 (Experimental)".
  - Build fields: `name`, `author`, `link`, `description`, `ascendancy`, `passives` (`id`, `level_interval`, `weapon_set` 0–2, `additional_text`), `skills` (with `support_skills`), `inventory_slots` (`unique_name` hints).
  - Rich-text markup is allowed.
  - Meta gems are unsupported. In-game creation or editing is "currently not supported."
  - Sources: [GGG Developer Docs – Game](https://www.pathofexile.com/developer/docs/game); [allthings.how](https://allthings.how/path-of-exile-2-build-planner-importing-build-files-in-patch-0-5/)
- **GGG on official builds.** GGG says the planner will never include official GGG builds, because "it's not on us to decide what's good." — [FRVR](https://frvr.com/blog/news/path-of-exile-2-build-planner-will-never-include-official-ggg-builds/)
- **Community sentiment** (weak evidence). Steam commenters (Apr 2025) dismissed Maxroll unless you played a Huntress, and pointed people to poe.ninja instead. — [Steam discussion](https://steamcommunity.com/app/2694490/discussions/0/598517419154098118)

### Inferences
- PoB-PoE2 owns "full DPS calc." Competing on calc depth is a multi-year effort. Niches better suited to a fast native Rust planner:
  1. **A `.build` authoring studio.** Per-node `level_interval` leveling order, weapon-set 1/2 passives, `additional_text` notes with markup preview, validated against the official tree. GGG gives no in-game editor and PoB just added `.build` import/export, so there's room for a better UX.
  2. **Tree diffing across patches** (e.g., 0.5 to 1.0, or hotfixes that refund points) and respec-cost or route planning.
  3. **Instant-launch, GPU-rendered tree** with search, path-finding and heatmap overlays (e.g., from poe.ninja exports, if their terms allow).
  4. **Interop hub** for PoB codes, tree URL v7, `.build` and pob.codes, addressing the link-format friction seen in issues #548 and #794.
- Avoid web-only features (ladder stats, build DBs). Maxroll, poe.ninja and Mobalytics have the data advantage there.

### Gaps
- I found no Reddit threads (r/PathOfExile2, r/pathofexile) via search, so I have no verified list of user complaints about PoB-PoE2 (performance, Lua UI, Wine/macOS) or about Maxroll and Mobalytics for 1.0.
- I didn't verify whether Maxroll or poe.ninja export `.build` files for 1.0, or whether the Exile Exchange app does anything planner-related.
- I didn't check poe.ninja's or Maxroll's terms on reusing their data.

## 4. State of PoE2 as of December 2026

### Takeaway
PoE2 left early access with **1.0 on December 11, 2026**. The release went free-to-play, finished the campaign, added Duelist and Shadow, and started the "Conquerors of Wraeclast" league. Hotfix 1.0.0c followed around Dec 16–17. The tree changed substantially at 1.0, and at least one hotfix reset ascendancy-like choices. Major tree changes arrive with each content patch (0.4 Dec 2025, 0.5 May 2026, 1.0 Dec 2026), with smaller wording and number changes in follow-up patches.

### Cited Findings
- **1.0 release.** Patch notes were posted Dec 7, 2026 and launch was Dec 11, 2026. 1.0 completes the main story, adds Duelist and Shadow, and makes the game free to play. The league is "Conquerors of Wraeclast." — [MassivelyOP](https://massivelyop.com/2026/12/09/path-of-exile-2-posts-1-0-patch-notes-for-new-league-items-and-classes-ahead-of-its-december-11-launch/); [games.gg 1.0 patch notes](https://games.gg/news/path-of-exile-2-1-0-patch-notes/); [TheClick](https://www.theclick.gg/path-of-exile-2-1-0-patch-notes/) (via search summary; MassivelyOP's page returned 403 when fetched directly)
- **Duelist tree changes.** 140 new Duelist passives in the Duelist/Mercenary section, plus two new keystones south-east of the shared start. — [search summary citing u4n/iggm 1.0 Duelist guides](https://www.u4n.com/news/path-of-exile-2-1-0-duelist-guide-class-ascendancies-skills-swords-and-builds.html)
- **Patch 1.0.0c** (Dec 17, 2026). Halved troop gold costs, renamed Crimson currencies to Sanguar, enabled 10 new maps, and reset Pathfinder Path Seeker choices. One outlet dates a big week-one patch to Dec 16 instead, so sources conflict on the date. — [mein-mmo](https://mein-mmo.de/path-of-exile-2-update-1-0-0-c-patch-notes/2/); [allthings.how](https://allthings.how/path-of-exile-2-1-0-0c-patch-notes/); [mmos.com](https://mmos.com/news/path-of-exile-2-week-one-patch)
- **Upcoming changes.** GGG has announced plans to improve league endgame and items based on feedback (Dec 17, 2026). — [MassivelyOP Dec 17](https://massivelyop.com/2026/12/17/path-of-exile-2-makes-plans-to-improve-its-league-endgame-and-items-thanks-to-player-feedback/)
- **Player count.** Reported Steam peak of about 682k concurrent at launch (per SteamDB, via the search summary). Unverified. — [search summary](https://tech.yahoo.com/gaming/articles/path-exile-2-devs-confirm-183845027.html)
- **Earlier content patches.** 0.4.0 "The Last of the Druids" (Dec 2025) and 0.5 (May 29, 2026, which introduced the Build Planner). — [GGG forum 0.4.0](https://www.pathofexile.com/forum/view-thread/3883495); [allthings.how 0.5](https://allthings.how/path-of-exile-2-build-planner-importing-build-files-in-patch-0-5/)
- **PoB-PoE2 still needed follow-ups after launch.** It shipped updated 1.0 passive wording on Dec 14 and moved quest nodes onto the tree on Dec 20, so tree data shifts within the first weeks of a release. — [PoB-PoE2 Releases](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/releases)

### Inferences
- **Plan for tree data versioning:** multiple tree versions per patch, migration of saved builds, and handling of node-ID removals. Expect a major tree change roughly every 4–6 months and minor ones in between.
- **Data must be updatable** without an app release (fetch data packs).

### Gaps
- I didn't fetch the official 1.0 or 1.0.0c patch notes from pathofexile.com directly.
- I found no confirmed date for the next content patch.

## 5. Data beyond the tree: what a planner needs and where to get it for PoE2

### Takeaway
Two sources cover most of it:
- **GGG `poe2-skilltree-export`** (official) for the tree.
- **RePoE-fork PoE2 JSON** (game version 1.0) for skill gems, mods, base items, stat translations and uniques.

Raw extraction via dat-schema (MIT) is the fallback. PoB-PoE2's data files (MIT code, GGG-derived data) are the richest pre-processed source, especially for calc-relevant mod parsing. For character import, there's the OAuth `/character/poe2` endpoint (closed registration).

### Cited Findings
- **Tree:** `data.json` plus `assets/` in [grindinggear/poe2-skilltree-export](https://github.com/grindinggear/poe2-skilltree-export). URL encoding is the PoE2 tree URL version 7 — [API Reference](https://www.pathofexile.com/developer/docs/reference)
- **Gems, mods, bases, stat descriptions, uniques, trees** (PoE2 1.0.0.5.3): `skill_gems.json`, `mods.json`, `mods_by_base.json`, `base_items.json`, `stat_translations/`, `uniques.json`, `passive_skill_trees/` — [RePoE PoE2](https://repoe-fork.github.io/poe2/)
- **Raw dat schema** for self-extraction (MIT, JSON published per commit) — [dat-schema](https://github.com/poe-tool-dev/dat-schema)
- **PoB-PoE2 data** covers "all skills and support gems, and most passives and item modifiers," including unique templates and 1.0 base types and mods — [PoB-PoE2 repo](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2); [Releases](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/releases)
- **Character import:** OAuth `account:characters` returns passives (`hashes`), `specialisations` set1–3, `skills`, equipment and `quest_stats` — [API Reference](https://www.pathofexile.com/developer/docs/reference)
- **Item and skill IDs for `.build` export:** skill `id` is a BaseItemTypes path, unique hints use the Words table name, and passives use string ids (e.g. `strength89`) — [Developer Docs – Game](https://www.pathofexile.com/developer/docs/game)

### Inferences
- **A Rust tree-first MVP needs only:**
  - the official tree export,
  - stat translations (for node text, if not already embedded in `data.json`),
  - ascendancy data.
- **Gems and items** can come later from RePoE-fork JSON.
- **Map to `.build` IDs.** The `.build` export needs BaseItemTypes paths and Words names, which RePoE `base_items.json` and `uniques.json` should supply.

### Gaps
- I didn't verify whether `data.json` embeds full stat text, or only stat IDs that need translation.
- I didn't verify whether the RePoE-fork PoE2 `passive_skill_trees/` differs from GGG's export.
- I didn't find an icon or art source with clear redistribution terms.
