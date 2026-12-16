# Implementation roadmap and release gates
Status: in progress — see the "Native QA checkpoint" below for what has landed as of 2026-12-16. [Architecture](ARCHITECTURE.md) · [Data contracts](DATA_CONTRACTS.md) · [Integrations](INTEGRATIONS.md).

**Open owner-reported tasks:** [Native parity backlog and acceptance checks (EL-01–EL-06)](NATIVE_PARITY_TASKS.md).

| Phase | Build | Release gate |
|---|---|---|
| 0. First technical spike | Rust workspace, native GTK window, CLI test harness, smallest build snapshot, three starter DBs (bases, skill gems and tree graph), read-only loader | Runs on target desktop offline with no web runtime; build/toolchain and dependency licenses recorded; DB open/close, accessibility and performance check with real data |
| 1. Data and build library | Materialize all named modules, immutable snapshots, manifest/hash QA, class projections, transactionally stored build revisions, legacy JSON import/export | Import chosen Demon Magus plus test builds in at least two other classes; delete the example and the last build, restart into an empty library, and explicitly restore a clean example without altering calculation fixtures; no settings/gear bleed; round-trip backup preserves known fields; invalid IDs/rolls and illegal routes fail diagnostically; legacy app stays untouched |
| 2. First vertical slice | Canonical Demon Magus read-only Overview with equipment, gem links and exact trace, pure stats/damage/minions/sustain/requirements modules | Canonical Entangle Fissure **25,195.15 tooltip DPS**, **149.08 Mana/s** continuous casting, **249/147/102 Spirit** total/reserved/free, **120+8** passives; source evidence and reproducible fixtures, no calibrated output. Add L21 current 2,825.82 fixture with its distinct inputs, older canonical states and Raxx only with explicit matching sources/conditions. Document mismatches separately |
| 3. Native editing parity | Equipment editor with build-linked sockets and effect traces, two-layer Gear Diff, gems/supports/tooltips, tree canvas and search, layouts/classes, class/ascendancy change preview, campaign, stats/sustain, Codex and progression with known socket art | Integrate the [working socket worksheet](EQUIPMENT_SOCKETS.md) into build revisions. In-game/planned separation survives edits, reloads and revision rollback; read-only diff leaves source revisions intact; targeted L90/86 STR/86 INT requirement, Shattering and weapon-scope fixtures; no geometry mismatch; keyboard-only editing path for critical controls |
| 4A. Imports | GGG-format and PoB2 first, then provider links from Mobalytics/Maxroll/PoE Vault as verified | Raxx+Ghazzy files, two PoB2 exports, exact/partial/malformed coverage; source-relative unresolved rows retained; one public-link smoke fixture per enabled provider. No silent auto-equips |
| 4B. Patch lifecycle | Historical archive, patch-feed discovery, staged ETL, impact/coverage screen, rollback | Replay adjacent patches with renames, changed supports and tree changes; interruption/rollback leaves old dataset and user builds usable; coverage report exposes historical gaps and pending claim checks |
| 4C. Loot filters | Library, lossless parser/formatter, simulator, quick/advanced editor, build overlay and native export | Corpus round trips including custom styles; checked support matrix; Clasped Sceptre/Bone Wand order and beam fixtures pass; installed file verified with owner-approved in-game reload; no catch-all hide on a failed or incomplete import |
| 4D. AI MCP | Optional read-only tools, then local edit proposals | Clean stdio handshake with one actual client, same engine outputs, no default network or arbitrary writes, stale proposal rejected, app approval required to commit |
| 4E. Crafting simulator | Catalog pools → verified currency actions → corruption and destructive branches → reproducible recipe odds | Follow [the crafting acceptance gates](CRAFTING.md); mark unknown odds, keep copied build items isolated, and never mutate the game |
| 5. Packaging and QA | Local install, distribution package prototypes (Flatpak preferred for SteamOS), release/license review, migration and offline recovery, Steam Deck/handheld support | Clean install → create/import → edit → calculate → export filter at least once on KDE and GNOME; enforce supported display backend, packaging and data update boundaries; plus once on a Deck-profile session (physical or documented VM), controller-only, 1280×800, offline, within perf budget |

4A through 4E may proceed independently after shared contracts are stable. Finish usable offline flows before optional direct web links. Phase 2 validates mechanics early instead of waiting for all screens. A phase is not complete just because its UI exists.

## Native QA checkpoint (16 Dec)

The GTK theme and window controls, persistent Builds home, canonical read-only build, planned gear and links, native passive artwork/minimap/filtering, human-readable Codex and first Entangle/gear-Spirit numbers now work. The Overview was reworked into a one-page document with the HTML-parity 16×8 equipment silhouette and both archived comparison cards (gates: 132 workspace tests, four themes, X11/Wayland, both perf sweeps). Phase 2 is partial: the native calculator covers the reviewed Entangle fixture only. Next: editable build revisions and backup/format import, Spirit reservation and mana recovery, then socket integration, wider skill/minion calculations and two-layer Gear Diff. The tree viewer now supports route planning in the UI — allocation/refund, point-free marks, Undo/Redo (Ctrl+Z/Ctrl+Y), a "Find routes" options panel with whole-route budget-validated apply, and the campaign-reward marker ring around the Infernalist portrait — on top of the `passives` backend (route planner + jewels + weapon-set logic). Open: claim-linked marker states (all markers render "unmatched" until native campaign links exist), full orbit/ascendancy artwork parity, and a clean @1080p + Deck-class re-measure of the tree-performance gate.

## Current private release vs HTML

The latest native QA covers one explicit pinned plan, local multi-build drafts,
caps and set isolation, per-piece calculated/evidence differences, and exact
ordinary workbench results. The protected HTML planner remains the cross-check.
Remaining tiers must not be presented as complete: general damage calculation
for every class/skill combination, current patch activation and complete history,
direct planner link adapters, unaudited corruption results and odds, full filter
editor compatibility, special jewels/alternate class portrait parity, and a
controller-only physical Deck run.

## Enforced quality gates (anti-regression)
Prose prescriptions do not prevent regressions: the tree pan/zoom stall shipped even though the architecture already prescribed cached geometry, culling, spatial-index hit-testing and layered drawing. Every known old-app defect is therefore paired with a *measured* gate, not a doc line. Full defect→gate rationale: [Master Plan §7](../PLAN.md). Gates that block merge or release:
- **Tree performance:** pan/zoom p95 ≤ 16.7 ms @1080p as a recorded frame-time trace in CI, re-run on a Deck-class profile; merge blocked on failure.
- **Golden-number parity:** Entangle Fissure 25,195.15 · 149.08 Mana/s · 249/147/102 Spirit · sustain 9,517.20 · Physical Mastery 11,619.56 · spell-crit 12,390.68 reproduced exactly in `cargo test`; tolerance only for declared internal floats.
- **No-placeholder:** CI scan; no tab ships empty without an explicit "in development" card + tracking issue.
- **Accessibility:** 100% buttons labeled, contrast ≥ 7:1, keyboard/gamepad-only critical path, checked per release.
- **Runtime hygiene:** no stray debug output; layout warnings (e.g. `GtkGizmo slider min width -2`) fixed before release.
- **Data integrity:** ETL `verify` (counts, hashes, cross-module refs) fails the build on drift; unverified data is badged (`verified/ingame/db/guide/patch/tbd`), never asserted as fact.

A phase is not complete because its UI exists; it is complete when its gates pass.

## Original implementation ticket
1. Add workspace and gtk-rs PoC without pulling in the existing browser bundle; write ADR for toolkit and data version selection.
2. Copy or read approved pinned inputs via the manifest, not from mutable online sources. Implement read-only release manifest loading and three initial repositories. Export a small public/synthetic test fixture and the owner profile fixture separately; no personal captures in public tests.
3. Render a native build header, read-only equipment slots, skill display and class tree pan/zoom from the same pinned revision. Add side-by-side terminal report for the first stat/calc trace.
4. Save actual regression artifacts for cold launch, dataset selection, offline load and a real tree pan; use the results to confirm the renderer before investing in styling. Proposed target on the owner’s desktop: warm load <=2 s for the pinned canonical build, normal pan/zoom p95 frame time <=16.7 ms at 1080p after warmup, no synchronous network and no stale view from rapid switching. These are engineering goals, not measured performance.
5. Freeze a tagged reference fixture from the old planner. Include matching revisions, class/level, both weapon sets, artifacts, explicit conditional modes, and exact ranges. Deterministic calculations must run headless in CI.

## Risks and ownership
| Risk | Mitigation |
|---|---|
| Semantics change or browser baseline is wrong | Typed source traces with independent game/PoB fixtures; record a correction instead of forcing parity |
| Class projections or stage IDs differ by patch | Version-pinned canonical graph + per-class deltas, explicit unresolved results |
| Direct links change or require sign-in | File/PoB fallback always works for supported exports; gate adapters and never require the web for editing |
| Historical data incomplete | Distinguish archived notes, validated datasets and playable archived builds; coverage ledger and explicit gaps |
| Lossless filter export with unknown syntax | Preserve source bytes, validate against pinned patch grammar, explicit unverified raw path |
| SDK or GTK changes | Keep networking/UI/SDK out of domain and calc; lock versions and test supported minimum |
| Source art, fixtures, and distro packaging | Provenance and license ledger before distribution; no third-party content bundled by assumption |
