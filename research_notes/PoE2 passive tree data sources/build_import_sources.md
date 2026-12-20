# Build Import / Suggestion Sources for a Third-Party PoE2 Desktop Planner (Rust), as of December 2026

Research date: 2026-12-20. This is not legal advice. It reports what the documents say. Verification notes:
- poe.ninja, mobalytics.gg and maxroll.gg returned HTTP 403 or 404 to the automated fetcher. Claims about their pages come from search-engine summaries and snippets, and are marked **[via search snippet]**. The poe.ninja docs page was not read directly.
- I did not try to get around poe.ninja's bot block, for example by spoofing a browser User-Agent. That block is itself a signal about automated access; see the poe.ninja section.

## 1. poe.ninja PoE2 builds/ladder data: APIs, format, terms, owner policy

### Takeaway
poe.ninja's own API reference names one public API surface: the **economy** endpoints under `/poe2/api/economy/...`. It classes the builds, profiles, character, Path of Building and auth endpoints as **internal, undocumented, unsupported and not for third-party use**. The reasons given are player privacy and server load, and misbehaving clients are blocked. A planner that respects these terms can deep-link users to poe.ninja pages, or let users paste poe.ninja PoB links and codes. It should not crawl poe.ninja's builds data.

### Cited Findings
- The poe.ninja API reference (`https://poe.ninja/docs/api`) says the documented economy overview endpoints are the supported public surface. The builds/profiles API and the character, Path of Building and authentication endpoints are "internal": undocumented, unsupported, not for third-party use, and liable to change or break at any time. **[via search snippet]** — [poe.ninja API Reference](https://poe.ninja/docs/api)
- Stated reasons: server load and player privacy. Players can hide characters or make profiles private, and serving that data to third parties directly would bypass that choice. Clients that misbehave, or that make excessive use of the economy endpoints, will be blocked. **[via search snippet]** — [poe.ninja API Reference](https://poe.ninja/docs/api)
- Economy endpoints documented for both games are under `/poe1/api/economy/...` and `/poe2/api/economy/...` (league and exchange overviews). Older community docs for `/api/data/...` may be out of date. **[via search snippet]** — [poe.ninja API Reference](https://poe.ninja/docs/api); a 2026 Russian forum thread reports that the old unofficial docs stopped working: [PoE forum 3925177](https://www.pathofexile.com/forum/view-thread/3925177)
- Third-party evidence: one PoE2 MCP server reported that poe.ninja moved its character and builds endpoints behind Cloudflare protection that blocks automated clients, and that project disabled those lookups. **[via search snippet; secondary]** — [HivemindOverlord/poe2-mcp](https://github.com/HivemindOverlord/poe2-mcp). An earlier version of the same project called a poe2 builds character endpoint and asked users to keep a public poe.ninja profile: [glama.ai mirror of poe_ninja_api.py](https://glama.ai/mcp/servers/@HivemindOverlord/poe2-mcp/blob/20a542602c458050a11aaf36584363dc53470d40/src/api/poe_ninja_api.py)
- Another third-party tool, a build-cost estimator, says it uses "poe.ninja's public economy API and the official trade site" and does not call the builds endpoints. — [yaredmax/poe-ninja-build-cost](https://github.com/yaredmax/poe-ninja-build-cost)
- poe.ninja PoB endpoints, as wired into the official PoB-PoE2 client (BuildSiteTools.lua): `matchURL "^https://poe2?%.ninja/?p?o?e?2?/pob/.+"`, `downloadURL "poe.ninja/poe2/pob/raw/%1"`, `postUrl "https://poe.ninja/poe2/pob/api/upload"` (field `code=`). These are user-initiated share links that PoB itself uses, which is a different use from bulk builds crawling. — [PathOfBuilding-PoE2 BuildSiteTools.lua](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/dev/src/Modules/BuildSiteTools.lua)
- poe.ninja Build Planner export (post dated May 29, 2026, with the 0.5 launch): any PoE2 character page can be exported as a GGG Build Planner `.build` file. The user can download the file or copy its JSON. The button sits beside the PoB export. **[via search snippet]** — [poe.ninja: Build Planner Export (Early Prototype)](https://poe.ninja/posts/poe2-build-planner-prototype)
- Data format of the internal builds API (JSON or protobuf): **not verified**. I could not fetch it, and the official docs do not describe it, so I make no claim.

### Inferences
- "rasmuskl" (Rasmus Kromann-Larsen, the poe.ninja author) has a stated policy in effect: it is the "internal / not for third-party use" wording on the docs page. I found no separate Reddit or forum statement from him in this session.
- A compliant planner can (a) accept poe.ninja PoB share links or raw codes the user pastes, fetched one at a time on a user action, (b) open poe.ninja builds pages in the user's browser for "suggestions", and (c) optionally use the economy endpoints for item prices, at low request volume, with caching and an identifying User-Agent. Bulk use of `/poe2/api/builds/...` or character endpoints to drive suggestions conflicts with the stated policy.
- Even the PoB raw-download route is listed under "Path of Building" endpoints that the docs call internal. Using it for single user-initiated imports is what PoB itself does, but it is not formally sanctioned. Treat it as best-effort that may break.

### Gaps
- Exact poe.ninja docs wording (direct quotes), rate limits, attribution or commercial-use terms: the page returned 403 to the fetcher, so I have only summaries.
- No poe.ninja Terms of Service page was found.
- Wire format of the internal builds API (protobuf or JSON) is not confirmed.

## 2. Path of Building (PoE2) build codes and paste/share sites

### Takeaway
A PoB code is URL-safe base64 of zlib-deflated PoB XML. The official PoB-PoE2 client knows 8 share sites and their raw-download URL templates: Maxroll, pob.codes, pobb.in, poe.ninja, poe2db.tw, Pastebin, PastebinP and Rentry. pobb.in's README explicitly invites third-party use of its raw endpoints if the client sends an identifying User-Agent. PoB itself is MIT-licensed.

### Cited Findings
- Encoding (export): `common.base64.encode(Deflate(self.build:SaveDB("code"))):gsub("+","-"):gsub("/","_")`. Decoding (import): `Inflate(common.base64.decode(buf:gsub("-","+"):gsub("_","/")))`. The result is XML passed to `build:Init`. — [PathOfBuilding-PoE2 ImportTab.lua](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/dev/src/Classes/ImportTab.lua)
- Site table from BuildSiteTools.lua (dev branch), entry: download template; upload endpoint:
  - Maxroll: `maxroll.gg/poe2/api/pob/%1`; POST `https://maxroll.gg/poe2/api/pob` (`pobCode=`); links `maxroll.gg/poe2/pob/<id>`
  - pob.codes: `api.pob.codes/%1/raw`; POST `https://api.pob.codes/pob/plain`
  - pobb.in: `pobb.in/pob/%1`; POST `https://pobb.in/pob/`
  - poe.ninja: `poe.ninja/poe2/pob/raw/%1`; POST `https://poe.ninja/poe2/pob/api/upload` (`code=`)
  - poe2db.tw: `poe2db.tw/pob/%1/raw`; POST `https://poe2db.tw/pob/api/gen`
  - Pastebin: `pastebin.com/raw/%1` (download only); PastebinP: `pastebinp.com/raw/%1`; Rentry: `rentry.co/paste/%1/raw`
  — [PathOfBuilding-PoE2 BuildSiteTools.lua](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/dev/src/Modules/BuildSiteTools.lua)
- pobb.in (source repo Dav1dde/pasteofexile, AGPL-3.0): "For third-party integrations there are currently two public URLs to retrieve a build: `/:id/raw` and `/u/:username/:id/raw`." It also asks: "Please always include a `User-Agent` which identifies your application and includes contact info", in the form `app-name/version hosted.domain (contact: ...)`. The README gives no rate limits or other terms. — [Dav1dde/pasteofexile](https://github.com/Dav1dde/pasteofexile)
- Note that PoB uses `pobb.in/pob/%1` while the pobb.in README documents `/:id/raw`. Both exist in their respective sources. — same two sources above
- PoB-PoE2 license: MIT. — [PathOfBuilding-PoE2](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2)
- A PoB code is not a GGG `.build` file and needs conversion. A community PoB-to-.build converter exists. **[via search snippet]** — [PoE forum: PoB-to-.build converter](https://web.poecdn.com/forum/view-thread/3931151)
- A forum user reports that PoB uses numeric passive hashes, while the GGG `.build` format uses string ids from the PassiveSkills table, so conversion needs a mapping. **[via search snippet]** — [PoE forum 3932993](https://web.poecdn.com/forum/view-thread/3932993)

### Inferences
- The PoB XML schema for PoE2 is defined only by the PoB code (MIT). A Rust planner can parse it with `base64` (URL-safe alphabet), `flate2` (zlib) and an XML crate, and can legally reuse parsing logic with attribution under MIT.
- pobb.in is the source with the most explicit third-party permission. Others (pob.codes, poe2db, Maxroll) are used by PoB but have no published third-party terms that I found.
- pobb.in's AGPL covers its server code, not the build data users paste. Fetching raw endpoints does not pull AGPL into the planner. That is an inference, not a statement from the source.

### Gaps
- No terms or rate limits found for pob.codes, poe2db.tw/pob, or Maxroll's `/poe2/api/pob/`.
- Pastebin ToS and API rules were not checked in this session.
- Whether pobb.in has a separate PoE2 subdomain was not confirmed. The README does not mention PoE2.

## 3. Official GGG APIs: PoE2 ladder, OAuth character/passives, public stash, registration, build suggestions

### Takeaway
GGG's API reference supports PoE2 for the **league ladder** (top 1000 only) and **account characters**, including passives, via OAuth. The **public stash API is PoE1-only**. New app registration is currently closed ("We are currently unable to process new applications."). Desktop executables are "permitted but discouraged" and must use a public OAuth client. GGG also publishes the PoE2 passive tree export on GitHub, and an official, documented, PoE2-only `.build` JSON format for its in-game Build Planner (launched with 0.5 on May 29, 2026). That format is the cleanest officially sanctioned export target.

### Cited Findings
- Registration: "We are currently unable to process new applications." — [GGG Developer Docs](https://www.pathofexile.com/developer/docs)
- Required User-Agent: `User-Agent: OAuth {$clientId}/{$version} (contact: {$contact}) ...`. Rate limits are dynamic ("These limits are dynamic and can change at any time depending on our requirements"); clients must honour the `X-Rate-Limit-*` and `Retry-After` headers. "Exceeding these limits frequently will result in your application access being revoked." Too many 4xx responses can also restrict access. — [GGG Developer Docs](https://www.pathofexile.com/developer/docs)
- Standalone executables are permitted but discouraged, and must use a public OAuth client. Secrets must not ship in binaries. One registered application per product. Public apps should show a "not affiliated with or endorsed by Grinding Gear Games" notice. — [GGG Developer Docs](https://www.pathofexile.com/developer/docs)
- Commercial use: "As a general rule, we cannot allow our Intellectual Property to be used to generate commercial revenue." — [GGG Developer Docs](https://www.pathofexile.com/developer/docs)
- Reverse-engineering: "It is against our Terms of Use (section 7i) to reverse-engineer endpoints outside of this documentation." Requests for internal website APIs "will be denied." Apps that interact with the game or its files are prohibited ("immediate account termination"). — [GGG Developer Docs](https://www.pathofexile.com/developer/docs)
- Ladder: `GET /league/<league>/ladder`, scope `service:leagues:ladder`, `realm=poe2` supported. "Each ladder only contains the top 15000 entries for PoE1, or the top 1000 entries for PoE2." `sort=` is PoE1-only. Event ladder is PoE1-only. — [GGG API Reference](https://www.pathofexile.com/developer/docs/reference)
- Characters: `GET /character[/<realm>]` and `GET /character[/<realm>]/<name>`, scope `account:characters`, `poe2` supported. Passives are returned inside the Character object. `specialisations` and `quest_stats` ("passives granted via quests") are marked PoE2 only. These endpoints cover the authorising user's own characters. — [GGG API Reference](https://www.pathofexile.com/developer/docs/reference)
- Public stash: `GET /public-stash-tabs[/<realm>]`, scope `service:psapi`, marked "PoE1 only". "There are currently limited APIs that return PoE2 game information." — [GGG API Reference](https://www.pathofexile.com/developer/docs/reference)
- Data export: "We do not officially provide access to any in-game data outside of our supported APIs. The exception to this is the Passive trees", with PoE2 tree at https://github.com/grindinggear/poe2-skilltree-export. — [GGG Data Exports](https://www.pathofexile.com/developer/docs/data)
- Build Planner `.build` format (PoE2 only, "Version: 1 (Experimental)"): a JSON file with a single Build object, placed in `Documents/My Games/Path of Exile 2/BuildPlanner` (Windows) and watched by the game. Fields: `name`, `author?`, `link?`, `description?`, `ascendancy?` (e.g. `Warrior1`), `passives?` (string ids such as `strength89`, or BuildPassive objects with `level_interval`, `weapon_set` 0-2, `additional_text`), `skills?` (BaseItemTypes ids such as `Metadata/Items/Gems/SkillGemEarthquake`, with `support_skills`), and `inventory_slots?` (`inventory_id`, `unique_name`, ...). "Editing or creating builds within Path Of Exile 2 is currently not supported." "Meta gems are currently not supported." — [GGG Developer Docs: Game / Build Planner](https://www.pathofexile.com/developer/docs/game)
- Build Planner launched with 0.5 "Return of the Ancients" on May 29, 2026. GGG described text-file imports from community sites, and a one-click subscribe API "in development". Jonathan Rogers on official builds: "It's not on us to decide what's good." A community ladder of popular builds on the website was floated as possible. **[dated: pre-launch reporting]** — [FRVR news](https://frvr.com/blog/news/path-of-exile-2-build-planner-will-never-include-official-ggg-builds/)

### Inferences
- Writing a `.build` file to the user's BuildPlanner folder is creating a documented file format that the game reads. That differs from "interacting with the game or its files" in the prohibited sense, because GGG documents the folder for this purpose. Still, confirm with GGG before shipping anything that touches game directories.
- Ladder-driven suggestions: the ladder endpoint gives rank, character name, class and level. Pulling each ladder character's passives would need endpoints the docs do not offer for other players, since the character endpoints are scoped to the authorising account. Suggestions from GGG data alone are therefore limited to ladder-level aggregates such as class and ascendancy popularity. I found no explicit GGG statement that permits or forbids "build suggestions" from ladder data.
- Because registration is closed, a new desktop planner may not be able to get an OAuth client at all. The design should not depend on it.
- GGG's general position on commercial revenue matters if the planner is ever monetised.

### Gaps
- Whether the "subscribe to build" API for websites shipped, and whether it is open to third parties: not confirmed in the docs I read.
- Ladder response fields for PoE2, such as whether ascendancy is included, were not checked in detail.
- When new-app registration will reopen: no date found.

## 4. Maxroll, Mobalytics, poe2db, poe.ninja planner links: APIs, exports, anti-scraping terms

### Takeaway
None of these sites publishes a public build API for third parties that I could find. Each exposes **user-facing exports**: PoB codes or links, and GGG `.build` files. Maxroll, poe2db and poe.ninja also host PoB upload and download endpoints that the official PoB client uses. I could not read the Maxroll or Mobalytics ToS (404/403), so I cannot quote their scraping clauses.

### Cited Findings
- Maxroll PoB endpoints, as used by PoB-PoE2: download `maxroll.gg/poe2/api/pob/<id>`, upload `https://maxroll.gg/poe2/api/pob`. — [BuildSiteTools.lua](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/dev/src/Modules/BuildSiteTools.lua)
- Maxroll has a partnership with the PoB team and runs its own poe2planner. **[via search snippet; titles only]** — [Maxroll: PoB2 release and PoB team partnership](https://maxroll.gg/poe2/news/pob2-release-and-pob-team-partnership); [Maxroll poe2planner alpha](https://maxroll.gg/poe2/news/announcing-the-maxroll-poe2planner-alpha)
- Maxroll legal: the privacy policy (last updated Nov 2023) says it "is part of our Terms of Service". The ToS itself was not retrieved; `https://maxroll.gg/terms-of-service` returned 404. — [Maxroll privacy policy](https://maxroll.gg/privacy-policy)
- Mobalytics publishes a PoE2 "build files" guide, which implies downloadable `.build` files for builds. **[via search snippet]** — [Mobalytics: build files](https://mobalytics.gg/poe-2/guides/build-files). The ToS page (`https://mobalytics.gg/terms/`) returned 403 to the fetcher, so its clauses are not verified.
- poe2db.tw: PoB share endpoints `poe2db.tw/pob/<id>/raw` and `POST https://poe2db.tw/pob/api/gen`, and a "Build Planner" wiki page documenting the `.build` format. — [BuildSiteTools.lua](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/dev/src/Modules/BuildSiteTools.lua); [poe2db Build Planner](https://poe2db.tw/Build_Planner); [poe2db PoB import page](https://poe2db.tw/pob)
- The poedb community wiki "Developer API" page says the PoE OAuth APIs are officially supported while the website API is not. **[via search snippet]** — [poedb Developer_API](https://poedb.tw/Developer_API)

### Inferences
- Safest pattern: let the user paste a link or code from any of these sites, and resolve it through the same per-link raw endpoints PoB uses, one request per user action. Do not crawl build lists or guide pages.
- Guide content, meaning text and curated builds, is the sites' own authored content. Redistributing it inside a planner, rather than linking to it, would need permission whatever their ToS says.

### Gaps
- Maxroll ToS and Mobalytics ToS anti-scraping or automation clauses: not retrieved. Read them manually in a browser.
- poe2db terms of use: not found.
- Whether Maxroll or Mobalytics expose a `.build` download URL pattern that is stable enough to link: not checked.

## 5. Compliance patterns used by other community tools

### Takeaway
Tools that have lasted keep to documented or explicitly offered endpoints: GGG OAuth and trade, poe.ninja economy, and pobb.in raw. They act only on a manual user action, send identifying User-Agents, and credit their data sources. I found little explicit compliance documentation from the overlays themselves in this session.

### Cited Findings
- GGG's overlay and macro rules for standalone apps: invocations must be manual, each performs one set function, only one game-affecting action per invocation, and screen, clipboard or log reads are limited to one per manual key press. — [GGG Developer Docs](https://www.pathofexile.com/developer/docs)
- Awakened PoE Trade (MIT) describes itself as a "Path of Exile app for price checking" and credits poe.ninja and poeprices.info in its Acknowledgments. The README does not spell out its compliance approach. — [SnosMe/awakened-poe-trade](https://github.com/SnosMe/awakened-poe-trade)
- poe-ninja-build-cost uses only poe.ninja's public economy API plus the official trade site, and reads builds data from the page itself rather than the builds endpoints. **[via search snippet]** — [yaredmax/poe-ninja-build-cost](https://github.com/yaredmax/poe-ninja-build-cost)
- PoB itself wires in share sites only for single user-initiated fetches and uploads. — [BuildSiteTools.lua](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/dev/src/Modules/BuildSiteTools.lua)

### Inferences
- A defensible design for a Rust desktop planner:
  1. Import from user-supplied PoB codes or links, and from GGG `.build` JSON files.
  2. Export to the GGG `.build` format and to PoB codes.
  3. Make "suggestions" by opening poe.ninja, Maxroll or Mobalytics pages in the user's browser, not by fetching and redistributing their data.
  4. Use GGG OAuth (public client, PKCE) only for the user's own characters, if registration reopens.
  5. Send an identifying User-Agent with contact info, cache responses, honour rate-limit headers, and show the GGG non-affiliation notice.

### Gaps
- Exiled Exchange 2 and poe-overlay compliance docs were not reviewed in this session.
- I found no public statements from GGG staff specifically endorsing or rejecting third-party "meta build suggestion" features.
