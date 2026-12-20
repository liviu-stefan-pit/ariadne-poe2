# Calc engine: feasibility report (Package J)

**Verdict: go, in stages.** A Rust port of PoB's calculation can match PoB exactly and runs
fast. Doing all of PoB is a large, ongoing job. The approach is safe only if two rules hold: every
mechanic is checked against headless PoB, and the engine reports what it doesn't model instead of
showing a wrong number. Both are built and working in this slice.

## What was built

- **`tools/pob-oracle/`**: headless Path of Building (PoE2) as a reference ("oracle"). It runs on PoB's
  own LuaJIT DLL through a tiny Rust host. Nothing is installed system-wide. Its scripts:
  - export PoB's game data and parsed modifiers to JSON (git-ignored);
  - build reference characters and print every output;
  - compute PoB's node power for every passive node.

  See its README.
- **`crates/calc`**: pure Rust, no UI, builds for `wasm32-unknown-unknown`. It contains:
  - the modifier system: base, increased, more, flags, overrides, and tags such as conditions, multipliers,
    per-stat, skill type and enemy condition;
  - PoB's flag matching and rounding rules;
  - the character base: attributes, life, mana, defences and resistances;
  - item local modifiers: weapon damage and speed, armour, evasion and energy shield;
  - skill data from the gem's stat sets and PoB's stat map, plus support gems;
  - offence: damage conversion and "gain as extra", hit chance against the enemy's evasion, speed, crit,
    enemy resistances and armour, average hit and DPS.

  Everything specific to a skill, item or node is data. The engine is about 2,350 lines of Rust, including
  data loading and unit tests, plus about 330 lines for the comparison tools.
- **`crates/calc/tests/reference.rs`**: fails if any output is more than 0.5% away from PoB, or if any node's
  power is off without the engine flagging it. It skips when the exported data is missing.

## Results

All numbers come from PoB commit `fe64d19` (0.27.0) against this engine, with the default enemy (PoB's
"Pinnacle boss": level 82, 50% elemental resistance, boss armour and evasion).

### Reference builds: 9 builds, all exact

| Build | Skill | Mechanics exercised |
|---|---|---|
| ranger-la-basic / -gear | Lightning Arrow (bow attack) | phys→lightning conversion, accuracy vs evasion, crit, gear locals, attribute nodes |
| ranger-la-supports | Lightning Arrow + Deliberation + Heft | support stat maps, support "more" multipliers |
| ranger-iceshot | Ice Shot | cold conversion, projectile flags |
| sorc-spark-basic / -gear | Spark (spell) | spell base damage, effectiveness scaling, ES gear |
| sorc-fireball | Fireball | fire spell, cast time |
| sorc-arc-supports | Arc + Controlled Destruction + Elemental Focus | supports, NeverCrit, "gain % as extra lightning" |
| warrior-boneshatter | Boneshatter (mace attack) | phys attack, enemy armour mitigation, additional attack time |

The comparison covered 28 outputs per build: TotalDPS, AverageHit, Speed, HitChance, CritChance,
CritMultiplier, min and max damage per type, Life, Mana, EnergyShield, Evasion, Armour, the four
resistances, and Str/Dex/Int. **Every output matches PoB to 0.0000%.** The target was 0.5%. The match is
exact because the engine copies PoB's rounding step by step. Most of the bugs found along the way were
rounding bugs (see below).

### Node power: 12,227 node checks, none silently wrong

For three geared builds (a bow attack, a spell and a mace attack), every unallocated passive node in the
tree (about 4,075 per build) was added on its own. PoB's outputs were compared with ours:

| Build | Within 0.5% | Off, but flagged "not modelled" | Off, not flagged |
|---|---|---|---|
| ranger-la-gear | 4048 / 4076 (99.3%) | 28 | **0** |
| sorc-spark-gear | 4044 / 4073 (99.3%) | 29 | **0** |
| warrior-boneshatter | 4050 / 4078 (99.3%) | 28 | **0** |

By node type: small nodes 99.9%, notables 99%, ascendancy nodes 97%, keystones 80–83%. The keystones
are the main gap: Chaos Inoculation, Blood Magic,
Eldritch Battery and similar each change the rules. The flagged nodes are mostly:
- keystones;
- distance conditions ("against enemies within 2m");
- modifiers that change the enemy;
- life reservation;
- life converted to energy shield;
- bleed and ailment immunity.

This is the most useful result. Most passive nodes are plain modifiers that a small engine handles. The
rest are caught by the "unread modifier" report: the engine records which stats it ever asks for, and any
modifier on the character that it never reads is listed. An effect the engine doesn't model therefore
shows up as "not calculated" instead of as a wrong number. When this check was added, about 200
silently-wrong nodes became flagged ones.

### Speed

| | Time (release build, this machine) |
|---|---|
| Full recompute: modifier database, defences, offence | **65–75 µs** on a quiet machine; budget was "well under 1 ms" |
| Node power, 300 candidate nodes | about 20 ms, so the whole tree (about 4,000 nodes) takes about 0.3 s |
| PoB's own node power for the whole tree (headless, same machine) | about 10 s per build |
| Data load (JSON) | about 130 ms |

Later runs, while other sessions loaded the machine, measured 220–750 µs per recompute. That is still
under budget, but noisy. `compare` reports the best of 5 batches. Nothing is optimised yet. Every query formats strings to look up names, and the modifier database is
rebuilt from scratch on every recompute. A 3–5× speed-up is available if node power over the whole tree
needs to feel instant.

### Bugs the oracle caught while building

These show why the checks matter. Each of them looked plausible and was wrong:

1. **"More" multipliers were rounded together instead of per stat.** PoB rounds each stat's product to 2
   decimals before multiplying them. Arc with two supports was 0.77% off until this was fixed.
2. **The gem name "Spark" resolved to a unique item's triggered Spark.** Gems were keyed by name and the
   last one written won. Damage matched anyway, but "triggered spell" nodes applied to normal Spark. Only
   the node power check exposed it. Names are now resolved through PoB's own `gemForBaseName`.
3. **Conditions PoB assumes when you use a skill** ("hit recently", "attacked recently") were missing.
4. **Combined defence stats** ("increased armour and evasion", "increased defences") were ignored. That
   was 41 nodes per build.
5. **The enemy being rare or unique**: PoB's default boss sets these conditions, and nodes such as
   "damage against rare and unique enemies" depend on them.

## What isn't modelled, and how big the full job is

PoB's calculation stack is about 42,000 lines of Lua, plus 165,000 lines of generated skill data, which
we export rather than port. The slice ports the core of about 6 of those files. Remaining areas, roughly
in the order a planner needs them:

| Area | PoB source (lines) | Size | Notes |
|---|---|---|---|
| **Any item text, not just known lines** | ModParser 7,600 | L | Today PoB's parser runs at export time on the lines in the specs. Real items need either a port of ModParser (a large pattern table) or an exported *template cache*: every affix and unique line from the game's mod list, with `#` placeholders, parsed once by PoB. The cache is the cheaper route. |
| Keystones and special flags | spread over CalcPerform / CalcDefence | M | About 30 keystones, each a small special case. 5–6 of the 30 are flagged above. |
| Skill completeness: multiple stat sets, skill parts, gem quality, +gem levels, support compatibility | CalcActiveSkill 1,250, CalcSetup 2,800 | M | Needed before most real builds are supported. |
| Configuration: enemy and player conditions, charges, buffs on/off | ConfigOptions about 2,000 | M | The first piece is in: enemy conditions. |
| Defences and EHP: per-slot defences, block, damage taken, EHP | CalcDefence 4,400 | L | Life, mana, ES, evasion, armour and resistances already match. |
| Ailments and damage over time: ignite, bleed, poison, shock, chill, freeze, electrocute | about half of CalcOffence (7,000) | L | No DoT numbers today. CombinedDPS is the hit DPS. |
| Buffs, auras, heralds, Spirit, reservation | CalcPerform 4,000 | M–L | |
| Weapon sets, dual wield, off hand, crossbow ammo, spears | CalcSetup / CalcOffence | M | |
| Minions, totems, traps, mines, triggers | CalcTriggers 1,200, minion paths | L | Reported as unsupported today. |
| Uniques' special behaviour, jewels and radius jewels, ascendancy mechanics | everywhere | L, long tail | This is where PoB keeps the most special cases. |

A rough total for parity with PoB on mainstream builds: **15,000–25,000 lines of Rust**. That is months
of focused work, done in stages, not one package. Exact parity on every unique is a permanent tail and
may never be finished. That is acceptable because of the reporting rule.

## Risks

1. **It's a moving target.** PoB2 and the game change every patch. Exported data updates automatically,
   but ported logic has to follow PoB's code changes by hand. *Mitigation:* the oracle, the reference
   builds and the node-power check, re-run against each PoB release, show exactly what changed. A PoB
   update becomes "re-run, read the diffs, port".
2. **The long tail.** The first 90% of nodes was cheap. The last few percent are special cases.
   *Mitigation:* the engine is never silently wrong (unread and unsupported reporting), so the planner
   can show "not calculated: Chaos Inoculation" instead of a wrong number. Before any number reaches the
   UI, the UI must carry those notes. Showing the numbers without them would give up the main protection.
3. **We match PoB, not the game.** Where PoB is wrong, we are too. This is acceptable: PoB is the
   community's reference.
4. **Data licensing.** PoB's code is MIT, so porting it is fine with its licence notice kept. The game data
   has no licence. As with the tree packs, the app can't ship it in the repository. The planner needs a
   way to produce the data pack on the user's machine, or a clear decision on distribution. This affects
   the whole project, not just the calculator.
5. **The web build isn't exercised yet.** The crate compiles for `wasm32-unknown-unknown`, but
   `GameData::load` reads a folder. A load-from-bytes entry point and a compact data pack (not 130 ms of
   JSON) are needed before it runs in the browser.
6. **The test coverage is narrow.** The reference builds are deliberately simple: one skill, plain rare
   items, no quality, no configuration. The exact match shows the core arithmetic and the data pipeline
   are right. It doesn't show the remaining areas are easy.

### The alternative: embed PoB's Lua instead of porting

This was rejected as the main path. LuaJIT doesn't run in wasm. PoB's startup takes seconds. Its node
power took about 10 s per build here, against about 0.3 s for our engine. It would also bring PoB's UI
architecture into the planner. It remains useful as a desktop-only "verify against PoB" tool, which is
how the oracle uses it.

## Recommendation

**Go, in stages, with the two rules above as hard requirements.** Every mechanic lands with oracle
cases. Every unmodelled effect is reported, and the UI shows it.

1. **J1: real builds.** Item-line template cache, keystones, multiple stat sets and skill parts, gem
   quality and +levels, support compatibility, basic configuration. Grow the reference set to about 30
   builds, including uniques and some imported real builds, with node power on all of them. Add a
   load-from-bytes data pack for wasm. *After J1, the planner's "Stage 2 node power" (roadmap) can ship
   for supported skills, with the not-modelled notes shown.*
2. **J2:** defences and EHP, ailments and DoT.
3. **J3:** buffs, auras, Spirit and reservation; minions, totems and triggers; weapon sets.
4. **J4:** uniques and jewels, as a long tail, driven by which ones real builds use.

**When to stop.** After J1, measure real imported builds rather than hand-made specs. If fewer than about
90% of them get their main-skill DPS within 0.5% of PoB, or a PoB release regularly takes more than a
session to catch up with, cut the scope back. "DPS for supported skills, plain node power" is still
worth having. Don't chase full parity in that case.
