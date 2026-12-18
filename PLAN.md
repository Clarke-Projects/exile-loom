# Demon Magus — Linux-Native Planner · MASTER PLAN v2

> **Master Plan v2 (this file)** unifies the owner's full feature spec with the implementation baseline. The authoritative *implementation* docs remain HAL's: [ARCHITECTURE](docs/ARCHITECTURE.md) · [DATA_CONTRACTS](docs/DATA_CONTRACTS.md) · [ROADMAP](docs/ROADMAP.md) · [INTEGRATIONS](docs/INTEGRATIONS.md) · [CRAFTING](docs/CRAFTING.md) / [CRAFTING_WORKBENCH](docs/CRAFTING_WORKBENCH.md). The binding module/UI contract (single-implementation map, data pipelines, UI rules, anti-drift governance — added 2026-12-17 after the full-app audit) is [UI_FORMALIZATION](docs/UI_FORMALIZATION.md). The original Phase-0 plan is preserved in **Appendix A**. The native GTK4 preview runs — follow [README](README.md) to start it.

**Project:** "Ice Plant Demon Magus" build planner → **Linux-native Rust desktop app**.
**Status:** Master Plan v2 · 2026-12-16, amended 2026-12-17 (full-app audit; binding [UI_FORMALIZATION](docs/UI_FORMALIZATION.md) contract; §7 lesson 11) · supersedes the Phase-0 plan; integrates HAL's architecture baseline.
**Toolchain (verified on this machine):** `rustc`/`cargo` **1.99.1** · GTK **4.24.2** · libadwaita **1.10.0** · SQLite **3.55.0** · git **2.56.1**.
**Division of labour:** HAL authors `crates/` + `docs/`; Hermes does QA / verification / planning. This plan is the shared north-star; `docs/` stay the implementation contract.

**Open native parity tasks:** [EL-01–EL-08 and acceptance checks](docs/NATIVE_PARITY_TASKS.md).

---

## 0 · Vision & non-negotiables

Port the single-file web planner (`My build/DemonMagus_BuildPlanner.html`, 2.1 MB, 13 tabs) into a **compiled, native Rust Linux desktop app** — and make it *better*, not just equivalent.

**Non-negotiables (owner, verbatim intent):**
- **Rust, full Linux desktop app, "no electron and any webshit"** — no Electron / Tauri / WebView / browser renderer / HTML-JS UI / background web server / account / internet dependency for editing or calculation. Network only as an *explicit* action (imports, updates).
- **Modular databases** (one per data domain) + **modular calculation units** (stats, damage, minions, …).
- **Do not recreate the problems of the old app** — every known defect gets a *measured enforcement gate*, not just a prose rule (§7). The tree-stall bug shipped despite the fix being prescribed in ARCHITECTURE; that is the lesson this plan is built around.
- **Single deterministic composition** per build revision — no what-if / pseudo-profiles (owner P0 decision: REMOVE).
- **Full feature set:** MCP for AI · import builds from online planners · patch-notes lifecycle with a correctness check · loot filters (FilterBlade-grade power, Last Epoch-grade convenience, build-derived) · a full crafting simulator (rolls, breakage, corruption) · **full Steam Deck compatibility**.

---

## 1 · Spec coverage matrix — every owner item → module → phase → gate

| Owner spec item | Implementation (crate / DB) | Phase | Acceptance gate | Detail |
|---|---|---|---|---|
| DB: base item types | `catalog` → `base-items.sqlite` | 1 | count + hash verify; reqs/sockets/art locator | DATA_CONTRACTS |
| DB: uniques | `uniques.sqlite` | 1 | 517 uniques; variant rows never merged | DATA_CONTRACTS |
| DB: affixes | `prefixes.sqlite` (+ combined Affixes view) | 1 | generation=prefix; families/tiers/ranges/weights | DATA_CONTRACTS |
| DB: suffixes | `suffixes.sqlite` | 1 | generation=suffix; separate domain | DATA_CONTRACTS |
| *(crafted/implicit/enchant mods)* | `special-mods.sqlite` | 1 | not faked as prefixes | DATA_CONTRACTS |
| DB: skill gems | `skill-gems.sqlite` | 1 | levels/quality/reqs/tags; minion templates → `minions.sqlite` | DATA_CONTRACTS |
| DB: support gems | `support-gems.sqlite` | 1 | categories/restrictions | DATA_CONTRACTS |
| DB: passive tree — **stat** nodes | `tree-graph.sqlite`; derived `passives/attributes.sqlite` and `passives/small.sqlite` | 1 | derives from source traits, not drawn size | DATA_CONTRACTS |
| DB: passive tree — **medium** nodes | `tree-graph.sqlite`; derived `passives/notables.sqlite` | 1 | 1,325 notable-class rows; 1,326 source notable flags | DATA_CONTRACTS |
| DB: passive tree — **big** nodes | `tree-graph.sqlite`; derived `passives/keystones.sqlite` | 1 | keystone trait, not display size | DATA_CONTRACTS |
| *(mastery / jewel / starts)* | `tree-graph.sqlite`; derived `passives/special.sqlite` | 1 | flags may overlap; no double-count | DATA_CONTRACTS |
| DB: per-class layouts | `classes/<class-id>.sqlite` (×12) | 1 | overlay (attrs/start/ascendancy), **not** copied graph | DATA_CONTRACTS |
| *(base↔affix pools)* | `item-pools.sqlite` | 1 | 2,114 bases × 102,627 pool-mods, ilvl gates | DATA_CONTRACTS |
| *(campaign / socketables / filter vocab / provenance)* | `rewards` · `augments` · `filter-vocabulary` · `provenance` | 1 | field-level source links; tombstones | DATA_CONTRACTS |
| Calc: **stats** | `calc::stats` (+`requirements`, `defence`) | 2 | raw+capped resists, armour/evasion, ES; unit checks | ARCHITECTURE §4 |
| Calc: **damage** | `calc::damage` | 2 | one result/skill part; PoB2 v0.26.0 fidelity; hit vs tooltip vs sustained | ARCHITECTURE §4 |
| Calc: **minions** | `calc::minions` | 2 | per-action speed; Magus socketed output per cast/hit | ARCHITECTURE §4 |
| *(sustain / mana / spirit / ailments / validation / diff)* | `calc::{mana_es,spirit,ailments,validation,diff}` | 2–3 | reservation budget; freeze build-up; deterministic deltas | ARCHITECTURE §4 |
| **MCP for AI** | `mcp` crate → `demon-magus-mcp` (stdio) | 4D | clean handshake; read-only first; stale proposal rejected; owner approval to commit | INTEGRATIONS §D |
| **Import builds from online planners** | `imports` crate | 4A | offline JSON · GGG `.build` · PoB2 · Mobalytics/Maxroll/PoE-Vault adapters; no silent auto-equips | INTEGRATIONS §A |
| **Patch notes → DB + correctness check** | `patches` crate | 4B | archive all official PoE2 notes; claims pipeline; positive+regression fixture per changed rule; rollback | INTEGRATIONS §B |
| **Loot filters** (manage · import/export · edit · build-derived) | `filters` crate | 4C | lossless round-trip; per-release parity matrix vs FilterBlade/NeverSink; LE-style per-rule UX; build overlay diff | INTEGRATIONS §C |
| **Crafting simulator** (rolls · breakage · corruption) | `crafting` crate + `crafting::workbench` | 4E | verified pools; pinned candidate lists (never fake odds); corruption/destructive branches; reproducible recipe odds | CRAFTING · CRAFTING_WORKBENCH |
| **Steam Deck compatibility** | `desktop` + packaging (§6) | 5 | **new — added by this plan**; full flow on Deck-profile session | §6 |
| GUI (native) | `desktop` crate (GTK4/gtk-rs) | 0–3 | offline, no web runtime; a11y; themed | ARCHITECTURE §1 |
| ETL / releases / fixtures | `xtask` | 0–1 | `fetch→normalize→build-data→verify→diff→promote`; machine-readable release report | DATA_CONTRACTS |

**Verdict:** the owner's database list is **fully covered** by HAL's DATA_CONTRACTS (with the affix/suffix and tree-size splits made correctly), and every feature in the spec has a crate + phase + gate. The two genuine gaps this plan closes: **Steam Deck (§6)** and **enforced non-regression gates (§7)**.

---

## 2 · Architecture (integrated baseline)

Full detail in [ARCHITECTURE](docs/ARCHITECTURE.md). Summary:

- **Toolkit:** **GTK4 via gtk-rs** (native widgets, portals, AT-SPI, theming). egui/eframe is a *fallback only* if a GTK spike misses acceptance after profiling. libadwaita optional; test KDE Plasma **and** GNOME. The branded dark palette is a GTK CSS provider — **no web runtime**.
- **12 crates**, dependency direction `desktop`/`mcp`/`xtask` → `app-core` (use cases) → `domain` (pure types) + pure `calc`/repositories. Stores never call UI/engine/MCP.
- **Tree canvas:** `DrawingArea` + Cairo, **with** cached geometry/textures, view culling, spatial-index hit-testing, layered draw, keyboard-accessible node list. *Profile real zoom/pan before dropping to lower-level GSK.* (§7 turns this from prescription into a gate.)
- **Storage:** immutable game datasets in XDG-data (atomic release-swap via manifest pointer); writable build/revision/filter/settings DB in XDG (separately migrated); downloads/thumbnails in XDG-cache. Open builds keep their snapshot; rollback switches the pointer, never user data.
- **Calc contract:** `evaluate(snapshot, revision, selected_weapon_set, explicit_context) → report`, every subtotal traced to modifier ID / item-node-gem instance / scope / operator / raw pre-display value. Unknown ≠ unsupported ≠ zero. No display-text regex in the calc path.

---

## 3 · Data architecture (owner's list → contracts)

Source-of-truth (measured, checksum-pinned — see DATA_CONTRACTS "local anchors"):
- `poe2.sqlite` (RePoE 1.0.0.4) — sha256 `b7c6a170…` — 24,714 entries · 2,114 base-pool · 102,627 pool-mod rows.
- `official-tree.json.gz` (GGG rev `73854d1d…`) — decompressed sha256 `765bcfa6…` — 5,593 nodes · 12 classes · 2,046 groups.

**Owner's 8 DB asks → correct schema (refinements A–D from Phase-0, now implemented):**
- *"affixes" + "suffixes"* → **`prefixes.sqlite` + `suffixes.sqlite`** (an affix *is* a prefix or suffix — `generation`; a combined Affixes search view is provided). Crafted/implicit/enchant mods → `special-mods.sqlite`, never faked as prefixes.
- *"passive tree: stat / medium / big"* → **one canonical `tree-graph.sqlite`** and derived `passives/{attributes,small,notables,keystones,special}.sqlite` presentation partitions. Source traits, not drawn size, determine classification; topology and legal allocations come from the canonical graph, not the derived partitions.
- *"each player class regarding layouts"* → **`classes/<class-id>.sqlite` overlay** (base attrs, start, ascendancy nodes, per-class overrides) — the tree is **one shared graph**, not 12 copies.
- *Added (owner's list omitted):* **`item-pools.sqlite`** (which affixes roll on which base, with ilvl gates — the backbone of best-in-slot), **`minions.sqlite`**, **`rewards`/`augments`/`filter-vocabulary`/`provenance`**.

**ETL acceptance:** `fetch`(opt-in) → `normalize` → `build-data` → `verify` → `diff` → explicit `promote`. Verify source hashes, schema/version, integrity, cross-module refs; count + distribution checks; class-route reachability; regression-safe unaffected rows; machine-readable release report (complete/pass/partial/blocked/unsupported). Keep the previous valid dataset installed.

---

## 4 · Calculation modules (owner's list → contracts)

Owner asked for **stats · damage · minions · "and so on"**. HAL's `calc` covers all three plus the sustain/ailment/validation layers a PoE2 planner needs:

| Module | Responsibility | Fidelity / gate |
|---|---|---|
| `stats` (+`requirements`,`defence`) | attributes, life/ES/mana/spirit, resists, armour/evasion | raw **and** capped; unit checks; golden fixtures |
| `damage` | hit, more/inc, conversion, pen, crit, tooltip-vs-expected | **PoB2 v0.26.0 `CalcOffence.lua`** (pinned); one result per skill part |
| `minions` | roster DPS, gem levels, per-action speed | Magus socketed output **per cast/hit**; never summon-time as cadence |
| `mana_es` | regen-vs-spend, time-to-empty, ES recharge vs regen | Lavianga flask separate; recharge delay separate |
| `spirit` | local sceptre once; global/conversion/order | flat reservations + type-specific efficiencies |
| `ailments` | freeze build-up, chill, shatter, armour-break | no fabricated target/behaviour |
| `validation` / `diff` | equip legality, gem/support restrictions, deterministic deltas | exact source coverage |

**Golden-test parity (the trust core):** the web planner's verified numbers are fixture tests the Rust calc must reproduce — Entangle Fissure **25,195.15** @ eff-L28 · **149.08** Mana/s · **249/147/102** Spirit · sustain **9,517.20** · Physical Mastery **11,619.56** · spell-crit **12,390.68** · Raxx ref **64,646.20** · L21 current **2,825.82**. *These values are regression fixtures, not a second calculator for Demon Magus. Shared skill projections select checked mechanics by skill/action data; availability varies by mechanic. The Entangle freeze/chill evidence panel is a separate observed-plan preview limited to verified modifier sources; it does not calculate enemy thresholds, freeze success, uptime or sustained damage. Full stats and ailment coverage remain partial (see §7 gap #7).*

---

## 5 · Feature deep-dives

### 5.1 MCP for AI — `mcp` crate (ROADMAP 4D · INTEGRATIONS §D)
Optional local `demon-magus-mcp` **stdio** binary (official Rust SDK). No listener, no auto-AI, no provider keys, no telemetry, no network by default. Read-only workspace grants; explicit build/dataset/revision IDs; structured errors; pagination + result caps; paths scoped to app data. Initial tools: `list_builds`, `get_build`, `get_catalog_record`, `calculate_build`, `explain_stat`, `compare_gear`, `validate_build`, `simulate_filter`, `get_patch_diff`. Next phase: MCP **proposes** structured edits into an inbox → GTK shows diff/warnings → **owner must accept** (transactional, expected-revision checked). Never arbitrary SQL / script runner / game-folder writes / auto-commit.

### 5.2 Build imports — `imports` crate (ROADMAP 4A · INTEGRATIONS §A)
Shared intermediate doc (source, format+schema, original hash, stage/level bounds, class, tree IDs+scoped allocations, exact items, gems/links/quality, campaign, warnings). Pipeline: import → parse/limits → map to dataset → inspect original-vs-proposed → save as **new** build/revision. Repeat-bytes → duplicate warning. **Never auto-merge** into the active build; show imported/missing/ambiguous/unsupported per stage. Providers: offline planner JSON · GGG `.build` · PoB2 export · Mobalytics → Maxroll → PoE Vault (user-export first; optional published-link adapter behind fixtures). Pin adapter version + fixture hash; no embedded-script execution; bound size/decompression; scope fetch to allowed hosts. Portable versioned export from day one.

### 5.3 Patch-notes lifecycle + correctness — `patches` crate (ROADMAP 4B · INTEGRATIONS §B)
Archive **all** discoverable official PoE2 patch notes (EA releases, hotfixes, edit history; platform-specific separately; PoE1/PTR never mixed into live rules). Pipeline: discovered → archived → candidate claims → matched typed records → independently verified → staged → approved → active. **Neither prose nor AI changes a live DB** — extraction (incl. AI) creates *reviewable claims* (location, old/new, mechanism), compared against machine-readable sources (GGG tree, official filter vocab, validated game data, pinned PoB) with conflicts flagged. Each changed rule ships ≥1 positive + 1 regression fixture vs unchanged golden cases. Immutable catalog releases (manifest, input hashes, schema, signatures, provenance); atomic pointer swap; open builds keep their snapshot; rollback switches the pointer, not user data; verify recovery after kill/disk-full/stale package. **This is the owner's "correctness check so all is working as intended."**

### 5.4 Loot filters — `filters` crate (ROADMAP 4C · INTEGRATIONS §C)
**Library:** filters + revisions, reversible archive, tagged campaign/map/strictness profiles, import/export game `.filter` + portable workspace, revision diff, pinned target patch (NeverSink templates optional, attributed). **Two editor levels:** *Quick* (ordered plain-language cards, drag/keyboard reorder, presets, in-game-like preview on example drops) and *Advanced* (full valid condition/operator/action coverage for the target patch, raw-rule editor). **Parity target:** a per-release matrix against the game's supported rule/effect surface + authored workflows — benchmarked against **FilterBlade's author-facing experience** and **NeverSink's PoE2 release**, with **Last Epoch's filter UX as the convenience model** (understandable per-rule edits + diagnostics, not syntax). **Parser/compiler/simulator:** lossless tokens+trivia with source spans; typed AST + opaque raw nodes; unedited imports round-trip byte-for-byte; no "verified for patch" export until unknowns resolved; simulate ordered rules with continuation/precedence; warn on invalid BaseType/dead rules/conflicts/unsafe paths; atomic export with backup; detect Steam/Proton paths for *suggestion only*; verify in-game reload manually. **Derive from build:** translate gear slots → legal bases → ilvl pools → strictness into a *reviewable, removable* overlay; explain every recommendation; encode only game-observable conditions; positive-highlights-first; build changes produce a diff, never a silent rewrite.

### 5.5 Crafting simulator — `crafting` crate (ROADMAP 4E · CRAFTING · CRAFTING_WORKBENCH)
Pure item/currency transitions with supported roll distributions + recipe analysis; **no game-account integration, no mutation, no live odds**. `crafting::workbench` already lands the first dry-run layer: Standard **Exalted** (rare + open slot → +1 mod) and **Regal** (magic → rare, +1 mod), over verified ordinary-equipment scope, using the item's *declared* rarity, rejecting corrupted/mirrored/unverified state. Output is a **pinned candidate list with per-candidate exclusion reasons — never a fabricated chance distribution**; multi-variable branches are visible but unchoosable until native joint-roll rules are pinned. Physics come from versioned item help in the pinned catalog; candidate affixes pass ilvl/capacity/family/group/tag checks. **Next (ROADMAP 4E):** corruption + destructive branches (vaal, corruption outcomes) and reproducible recipe odds; mark unknown odds explicitly; keep copied build items isolated. Test anchor: Bone Wand pool **519** (top spell-dmg prefix excluded at ilvl 79, selectable at 80 → chosen 57 in 52–57).

### 5.6 Steam Deck compatibility — **added by this plan** (§6)

---

## 6 · Steam Deck compatibility (NEW — was missing from the docs)

The owner requires "full compatibility with Steam Deck." Neither ARCHITECTURE nor ROADMAP names it (only "high-DPI / lower-resolution layouts" + KDE/GNOME testing). Concrete plan:

**Target profile.** SteamOS (Arch-based, Gamescope/KWin session) **and** desktop Linux. Handheld hardware: 7″ **1280×800** touch screen, 4-core Zen2 APU + 8-CU GPU (often the *only* GPU path — no discrete GPU assumed), 16 GB unified memory.

| Concern | Requirement | Gate |
|---|---|---|
| **Display / layout** | Responsive at 1280×800; readable type at small size; scalable UI; no horizontal scroll on Overview/Equipment/Tree | Layout test at 1280×800 + 1920×1080; no overflow |
| **Input — controller-first** | Full gamepad navigation of every page (StackSwitcher, gear grid, tree pan/zoom/allocate, editors); GTK actions + focus order | Keyboard/gamepad-only pass for critical controls (already a ROADMAP-3 gate — extend to gamepad) |
| **Input — touch** | Touch targets ≥ ~48 px; tree pan/zoom via touch drag/pinch where GTK allows; stylus/mouse fallback | Touch smoke on Deck session |
| **Performance (APU)** | Warm load ≤ 2 s; tree pan/zoom **p95 ≤ 16.7 ms @ 1080p** *and* measured on Deck-class hardware; software-raster fallback (Vulkan layer may be absent — cf. the `liblsfg-vk-layer` skip warning) | CI perf budget (§7) run on a Deck-like profile, not just the dev workstation |
| **Packaging** | **Flatpak preferred** (SteamOS-friendly, sandboxed via portals) + AppImage/.deb for desktop; offline baseline ships with the app | Clean install on SteamOS-profile; portal file access works |
| **Game-dir access** | Loot-filter install/verify reaches the Steam/Proton folder **via the file portal** (no broad home access by default) | Portal round-trip fixture |
| **Offline-first** | Editing + calculation never require network (matches handheld offline use); network only for explicit import/update | Offline-flow test (ROADMAP-5 gate) |
| **Session reality** | Test under Gamescope/KWin, not bare GNOME; verify AT-SPI + high-DPI | Deck or Deck-like VM session recorded |

**Acceptance gate:** the full *create/import → edit → calculate → export loot filter* flow completes on a Deck-profile session (or a documented Deck-like VM) with controller-only input, at 1280×800, offline, within the perf budget. **Open question for owner (§10):** is a physical Deck available for the acceptance run, or do we standardise on a Deck-like VM profile?

---

## 7 · Lessons learned → ENFORCED gates ("do not recreate the old app's problems")

**Meta-lesson first:** *prose prescriptions do not prevent regressions.* The tree-stall bug shipped even though ARCHITECTURE §1 already prescribed "cache geometry and textures, cull, spatial-index, draw in layers." Therefore **every row below pairs a prevention with a measured/automated gate** — a doc line is not enough.

| # | Old-app problem (evidence) | Root cause | Prevention | **Enforcement gate (measured/automated)** |
|---|---|---|---|---|
| 1 | **Tree zoom/pan stalls the system** (native, CRITICAL, 2026-12-16 — see `CRITBUG_2026-12-16_PASSIVE_TREE_PERF.md`) | Per-node `clip()`+pixbuf repaint every frame; ~51k set lookups/frame; minimap fully redrawn; no cache/throttle | Implement ARCHITECTURE §1 tree prescription (cache/snapshot per zoom bucket, precomputed allocated flags, batched sprites, cached minimap, frame-clock throttle) | **CI perf budget:** pan/zoom p95 ≤ 16.7 ms @1080p, recorded as a frame-time trace; **merge blocked on failure.** Re-run on a Deck-class profile (§6) |
| 2 | **Placeholder pages** (Codex shipped empty) | Pages rendered with no real data | No-placeholder rule: a page shows real data **or** an explicit "in development" card + tracking issue | CI scan for placeholder strings; per-release QA sweep of every tab |
| 3 | **Invented / unverified data** ("there is no sapphire — do not invent things") | Unverified facts presented as truth | All data from checksum-pinned sources; status badges `verified/ingame/db/guide/patch/tbd`; `provenance.sqlite` | ETL `verify` (counts+hashes) fails the build on drift; golden tests; QA spot-checks vs the catalog |
| 4 | **What-if / pseudo-profile confusion** (web) | Manual what-if profiles beside the real build | Deterministic single composition per revision (owner P0: REMOVE what-if) | State test rejects multi-profile/what-if state; in-game/read-only views never mutate the saved build |
| 5 | **Dual active-state bug** (web Gear tab) | UI state duplicated across widgets | Single source of truth for selection/active state | UI state test per tab |
| 6 | **Runtime layout warnings** (`GtkGizmo slider min width -2`) | Widget sized below zero | Validate widget sizes | Runtime-warning sweep in QA; fix before release |
| 7 | **Thin Overview** (3 metrics vs the web full sheet) | Incomplete data surfaced | Overview = full character sheet (resists, Str/Dex/Int, armour/evasion, recovery) | Parity checklist vs web Overview (`GAP_ANALYSIS_2026-12-16_NATIVE_VS_WEB.md` §A) |
| 8 | **Accessibility gaps** | Unlabeled controls, contrast | Labeled controls, ≥ AAA contrast, keyboard nav, AT-SPI | a11y audit per release: 100% buttons labeled, contrast ≥ 7:1, keyboard-only critical path |
| 9 | **Dev CLI noise** (web console spam) | Debug output in normal runs | Log hygiene; warnings only | Startup-log review (no stray debug; the Vulkan-layer skip is documented, not hidden) |
| 10 | **Numbers drifting from verified canon** | Calc edited without parity check | Golden fixtures locked | CI: `cargo test` reproduces 25,195.15 / 149.08 / 249-147-102 / 9,517.20 / 11,619.56 / 12,390.68 exactly; tolerance only on declared internal floats |
| 11 | **Shared-system drift** (2026-12-17 full-app audit: two skill-gem UIs with different results, build-conditional "Edit planned Entangle" editor, workbench docs describing a superseded shelf layout, phantom `domain` crate in the architecture table) | No formalized module-ownership map; pages free-forked domain views; docs drifted from shipped UI | Binding contract `docs/UI_FORMALIZATION.md` (§1 owner rules, §2 single-implementation map, §3 pipeline contract, §4 UI rules, §5 governance) + ARCHITECTURE §7 | **Board-decision rule** (a second implementation of an existing domain requires a board entry first), shared-surface display tests (`native_qa.sh` craft gates), and consistency claims require two-surface bundle-probe evidence (footer revision + screenshots of every surface showing the domain) — single-surface or boot-check-only claims are rejected |

---

## 8 · Unified roadmap (Phase-0 + HAL's ROADMAP merged)

| Phase | Deliverable | Gate |
|---|---|---|
| **0 · Spike** *(done)* | Rust workspace, GTK window, CLI harness, smallest snapshot, 3 starter DBs (bases, skill gems, tree graph), read-only loader | runs offline, no web runtime; DB open/close + a11y + perf checked |
| **1 · Data + build library** *(mostly done)* | all named modules, immutable snapshots, manifest/hash QA, class projections, revisioned build store, legacy JSON import/export | import Demon Magus + 2 other classes; no bleed; round-trip backup; invalid IDs/routes fail diagnostically |
| **2 · First vertical slice** *(partial)* | read-only Overview (equipment, gem links, exact trace) + pure stats/damage/minions/sustain/requirements | canonical **25,195.15 / 149.08 / 249-147-102**; L21 2,825.82 fixture; reproducible fixtures |
| **3 · Native editing parity** | equipment editor + sockets + effect traces, two-layer Gear Diff, gems/supports/tooltips, tree canvas + search + allocate/refund, class/ascendancy change preview, campaign, Codex + progression | socket worksheet integrated; planned-vs-ingame separation survives edits/reloads/rollback; keyboard-only critical path |
| **4A · Imports** | GGG + PoB2 first, then Mobalytics/Maxroll/PoE-Vault | Raxx+Ghazzy files, 2 PoB2 exports; exact/partial/malformed coverage; no silent auto-equips |
| **4B · Patch lifecycle** | historical archive, feed discovery, staged ETL, impact/coverage screen, rollback | replay adjacent patches; interruption/rollback keeps old dataset + builds usable; coverage report |
| **4C · Loot filters** | library, lossless parser/formatter, simulator, quick+advanced editor, build overlay, native export | corpus round-trips; support matrix; Clasped Sceptre/Bone Wand fixtures; owner-approved in-game reload |
| **4D · AI MCP** | read-only tools, then local edit proposals | clean stdio handshake; same engine outputs; stale proposal rejected; owner approval to commit |
| **4E · Crafting simulator** | catalog pools → verified currency → corruption/destructive branches → reproducible recipe odds | CRAFTING gates; unknown odds marked; copied items isolated; never mutates the game |
| **5 · Packaging + QA + Steam Deck** | local install, distribution prototypes (Flatpak/AppImage/deb), license review, migration + offline recovery, **Deck-profile acceptance (§6)** | clean install → create/import → edit → calculate → export filter on **KDE + GNOME + Deck-profile**; controller-only at 1280×800 offline within perf budget |

4A–4E may proceed independently once shared contracts are stable. **A phase is not complete just because its UI exists** — every phase's gate above is measured, not asserted.

---

## 9 · Verification & acceptance strategy (how we *prove* it, not claim it)

1. **Golden-test parity** — canonical numbers reproduced exactly in CI (§7 #10).
2. **Enforced perf budgets** — tree pan/zoom p95 ≤ 16.7 ms + warm load ≤ 2 s, measured (frame-time trace) on workstation **and** Deck-class profile; merge blocked on failure (§7 #1).
3. **ETL verify + provenance** — counts/hashes/schema/cross-refs; field-level source links; release report (§3).
4. **Patch correctness** — positive + regression fixture per changed rule; AI/prose never writes the live DB (§5.3).
5. **No-placeholder + a11y + warning-hygiene sweeps** every release (§7 #2/#6/#8/#9).
6. **Deterministic composition** — single revision, no what-if; read-only views never mutate (§7 #4).
7. **Executable QA over claims** — Hermes verifies by running the built binary + tests + live reads/screenshots, never boot-check-only.

---

## 10 · Open questions (owner)

1. **Steam Deck acceptance:** physical Deck available for the §6 run, or standardise on a documented Deck-like VM profile?
2. **Packaging priority:** Flatpak (SteamOS-friendly) vs AppImage vs .deb first?
3. **Loot-filter economy refresh** (optional later adapter with its own source/licensing gate) — in scope now or later?
4. **Import provider order** among Mobalytics / Maxroll / PoE Vault (INTEGRATIONS lists them in that order — confirm)?
5. Most Phase-0 open decisions are now **resolved by HAL's docs**: GTK4 (not egui), prefixes/suffixes separate, tree small/notables/keystones split, per-class overlay DBs, SQLite-per-module, Rust `xtask` ETL.

---

## Appendix A · Phase-0 anchors (preserved from the original plan)

- **Catalog** (`poe2.sqlite`, sha256 `b7c6a170…`): entries 24,714 (Modifiers 18,697 · Base items 3,474 · Supports 708 · Skills 595 · Uniques 517 · Augments 318 · Reference 308 · Spirit gems 49 · Other gems 48) · base_pool 2,114 · pool_mods 102,627.
- **Tree** (`official-tree.json.gz`, decompressed sha256 `765bcfa6…`, GGG rev `73854d1d…`): 5,593 nodes · 12 classes · 2,046 groups · notables 1,326 · keystones 38 · masteries 435 · jewel-sockets 67 · attribute nodes 305 · ascendancy nodes 676 (3/class) · skillOverrides 324. Offline projection is 4,995 nodes (raw ≠ projected — keep distinct).
- **Golden numbers (web planner, HAL-verified):** Entangle Fissure 25,195.15 @ eff-L28 · sustain 9,517.20 · Physical Mastery 11,619.56 · spell-crit 12,390.68 · Raxx ref 64,646.20 · L21 current 2,825.82.
- **Phase-0 refinements A–D** (affix=prefix/suffix; tree stat/medium/big = small/notable/keystone; class layouts are an overlay; base↔affix pools added) — all now reflected in DATA_CONTRACTS.

## Appendix B · Relationship to the web planner & HAL

The web planner (`My build/`, HAL's) stays the **reference and behavioural spec** — unchanged, usable in parallel. This native app is a **port + modularization + improvement**: same authoritative data, same verified formulas (locked by golden tests), same deterministic single-build composition, **plus** the features the web app never had (MCP, patch lifecycle, first-class loot filters, crafting simulator, Steam Deck) and **none of its defects** (§7). HAL authors `crates/` + `docs/`; Hermes provides QA, verification and this plan. Nothing here changes the web planner.