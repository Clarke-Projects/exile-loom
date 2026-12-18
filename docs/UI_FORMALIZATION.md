# Exile Loom — UI & Module Formalization

Status: binding contract, 2026-12-17 (owner-directed, post-audit). Owners of this document: HAL (implementation) + Hermes (verification). Supersedes any conflicting informal claim in older notes. Companion to [ARCHITECTURE](ARCHITECTURE.md) (workspace/dependency direction, calculation contract) and [PLAN.md](../PLAN.md) (north star).

**Why this document exists.** The 2026-12-17 full-app audit found the app's systems drifting apart: two skill-gem UIs with different results, a build-conditional "Edit planned Entangle" editor, a crafting workbench whose docs described a shelf that no longer exists, and a passive-hub overlap left unfixed for a day. Root cause: no formalized statement of *which module owns which domain* and *how UIs must be composed*. This document is that statement. Rules here are enforced by review + the gates in §6, not just prose.

---

## 1. The two owner rules (verbatim, binding)

1. **"These are app-wide systems and can't differ!"** — Any domain shown in more than one place (skill gems on Overview and in the Skill Gems tab, crafting in the workbench and in equipment tooltips, passives in the graph and hub) MUST be produced by ONE module fed by ONE data pipeline. Same inputs ⇒ same numbers, same layout semantics, everywhere.
2. **"We do not implement it per build — the systems must work independently from the builds!"** — No UI, calculation, or data path may branch on *which build is selected*. The Demon Magus build is a regression fixture, never a special case. Build-specific panels are a defect on sight.

## 2. Single-implementation map (who owns which domain)

**Implementation checkpoint.** The table sets ownership, not completion. Draft
skill groups and ordinary snapshot skill groups call the same headless
`calc::skill_system::evaluate_group`. The two saved formats still need
adapters. The reviewed legacy advanced spell, minion, and character-sheet
paths remain until the common service can reproduce their verified results.
The shared Character Stats core handles recognized attributes, resistance
contributions and caps, maximum Life/Mana, Mana regeneration, planned
Armour/Evasion, Energy Shield/recharge/regeneration, and verified Spirit
pool and reservation arithmetic. Draft reservation selections are recorded per
weapon set. Missing activation, external grants, unmodeled modifiers, or an
unknown active roster prevent an authoritative balance; equipped is not the
same as active. Older saves have no recorded activation until the user
records it. Unsupported conditional recovery and special redirects are still
incomplete across save formats.

One row per domain. A domain has exactly one owning module; every page that shows the domain mounts that module. Forking a second editor/view/panel for the same domain is prohibited.

| Domain | Owning module (single source) | Data pipeline (single source) | Mounted by |
|---|---|---|---|
| Skill gems & sockets | `desktop/src/skill_browser.rs` (`skill_browser::page`) | `builds` projections → `calc::skill_system` (ordinary groups); `app-core::skills` adapts snapshots and retains reviewed advanced calculations during migration | Skill Gems tab (`build_view::skills`), Overview gem section (`build_view::overview_campaign`), gear-roll deck |
| Gem edits (shared state) | `skill_browser::GemEdit` + `CaptureEdit`, one `Rc<RefCell<Option<GemEdit>>>` in `main.rs` | one gem action re-renders tab, overview, gear-diff and minions pages | `main.rs` wiring |
| Crafting workbench | `desktop/src/crafting_view.rs` (UI) + `crates/crafting/src/workbench.rs` (engine, pure) | `crafting::workbench::preview` / `preview_extended` / `choose_branch`; `has_verified_server_odds() == false` | Crafting page (ring layout, §4.1) |
| Passive tree | `desktop/src/passive_view.rs` (graph canvas) | `passives` crate + store | Passive Tree page |
| Passive hub overlay | `desktop/src/passive_hub.rs` | same projection as the graph | Hub overlay (122% clipping independently replayed on release `9906149`) |
| Equipment & slots | `desktop/src/equipment.rs`, `workspace_view/inline_equipment.rs` | `builds` store revision; `app-core::gear_diff` for diffs | Equipment page, inline editor, gear-roll deck |
| Gear diff | `desktop/src/gear_diff.rs` | `app-core::gear_diff` use case (typed report, headless) | Equipment Diff page, overview |
| Spectres | `desktop/src/spectre_view.rs` (Codex → Spectres) + bind flow in `workspace_view/gem_board.rs` | `builds` drafts: `spectre_choice` / `bound_spectre` persisted per gem | Codex Spectres page, gem bind flow |
| Codex / uniques | `desktop/src/codex_view.rs` | `catalog` (pinned CATALOG_SHA) | Codex page |
| Builds library / home | `desktop/src/build_home.rs`, `build_view.rs` | `builds` store (revisioned SQLite) | Home, library dialogs |
| Filters | `desktop/src/filter_view.rs` + `crates/filters` | `filters` crate (lossless parser/compiler) | Filters page |
| Campaign / progression | `desktop/src/campaign_view.rs` | `builds` campaign state | Campaign page, overview stack |
| Minions | `desktop/src/minions_view.rs` | `calc` minion module + fixture | Minions page, gem inspector links |
|jewels / socket caps | `desktop/src/jewel_view.rs`, `crates/sockets` | `sockets` crate | Jewel page, equipment |
| Patch notes lifecycle | `desktop/src/patch_recipe.rs` + `crates/patches` | `patches` crate (extracted claims, reconciliation) | Patch page |
| Data audit / evidence | `desktop/src/data_audit_view.rs`, `evidence_view.rs` | catalog validation + audit fixtures | Audit page |
| Chrome / navigation / footer | `desktop/src/main.rs`, `navigation.rs`, `chrome.rs` | app stack; `DEMON_SOURCE_REVISION` (build script) → footer "Active build: … · Release \<sha8\>" | whole app |

**Removed-by-rule:** `desktop/src/planned_skill_editor.rs` ("Edit planned Entangle") is a build-conditional shadow duplicate of `skill_browser` (board T3) — it must be deleted or folded into `skill_browser`; it may not survive as a special case.

## 3. Data pipeline contract (how views get truth)

1. **Stores never call the UI.** `builds`/`catalog`/`crafting`/`calc` return typed facts; `desktop` renders them. No store → widget imports (enforced by dependency direction, ARCHITECTURE §2).
2. **One projection per domain display.** A page never re-derives domain values itself; it consumes the projection fixture (`socket_projection::evaluate` for gems, `workbench::preview*` for crafting, `gear_diff` for diffs). Two pages showing the same domain call the same projection with the same inputs.
3. **Fail-closed data.** Unknown stays unknown (never 0); unverified eligibility is a reason string, never a probability; invalid imports are rejected without mutation; scratch files from another release fail closed.
4. **Revision tagging.** Every rendered result carries the revision/weapon-set/dataset it was computed from; a stale result is dropped, not shown (ARCHITECTURE §3 worker rule).
5. **No display-text parsing in the calculation path.** One native modifier → one typed effect or a diagnostic (ARCHITECTURE §4).

## 4. UI formalization (how the UI has to be)

### 4.1 Layout patterns (owner-approved, 2026-12-17)

- **Item-centric workbench (crafting):** currencies arranged as a ring around the item card (current: 4 + 1 + 4 grid, Regal top-center), *not* a shelf/flowbox. Item state (level/rarity/flags + scratch actions) is a **vertical panel on the right**, never a horizontal strip under the card. The card is a **panel** (explicit background/border), content centered, art ≥ 88 px.
- **Card + inspector (skill gems):** gem list as cards (icon, name, Base Lv, damage boxes) + **round sockets** (never stretched rows) + right inspector with the damage breakdown ("Skill damage", per-hit ranges, tooltip DPS, casts/s, crit, mana/use). The Overview section and the tab are the same component (§2), not similar-looking copies.
- **Page anatomy:** content viewport (scrolls internally) + app footer always visible at 900 px height (ring rework regression 2026-12-17: fixed top content must leave the footer room; viewport `min_content_height` budgeted accordingly).
- **Touch/Deck:** interactive targets ≥ 48 px (ARCHITECTURE §6); workbench tiles ≥ 86 px min-height.

### 4.2 Interaction & state conventions

- **Selection is visible:** selected card/tile/row has an unmistakable outline (current: green) — owner rule from 2026-12-16/17.
- **Empty states explain:** a blank list is a defect; every empty result names the reason ("No matching outcomes — adjust the filter…", "Open a base above to see eligible outcomes.").
- **Primary action is emphasized** (`suggested-action`); destructive/hazard actions are not primary and are click-to-inspect only where outcomes are unverified (Vaal/Chance/Architect).
- **Undo/redo is first-class** where mutation happens (crafting: Ctrl+Z / Ctrl+Shift+Z, buttons always enabled, history expander auditable).
- **Drop semantics match in-game semantics:** dropping a currency tile on the item *applies* it (picked candidate, else first eligible at minimum verified rolls) — not merely selects (fix `a072826`).

### 4.3 Naming & hook contract

- Widget names are kebab-case `set_name` hooks used by CSS and display tests: `craft-item-card`, `craft-currency-tiles`, `craft-tile-{idx}`, `craft-stats-panel`, `craft-candidates`, `craft-existing-*`, `craft-branch-detail`, `craft-status`, `craft-status-detail`, `craft-controls-strip`, etc. **Renaming a hook breaks the display tests and CSS — treat names as public API.**
- CSS classes: `craft-*` for workbench, `title-2/4`, `dim-label`, `boxed-list` for structure.

### 4.4 Content honesty (pinned-art & odds policy)

- **No generated/interpolated icon substitutes.** Orb/item art comes only from the pinned game exports (`assets/catalog-art/poe2-codex/<hash>.webp`); blurry source art is an asset-capture task, never a code "fix".
- **No invented probabilities.** `has_verified_server_odds() == false` → UI shows candidates + exclusion reasons + "server odds unavailable", never percentages.
- **Currencies without pinned semantics are not offered** (hazard orbs show verified rules only).

## 5. Anti-drift governance (how this stays true)

1. **New page showing an existing domain ⇒ mount the owning module (§2). Creating a second editor/view/panel for that domain requires a board decision first.** (This rule alone would have prevented the gem split and the Entangle special case.)
2. **Shared-system changes land once** in the owning module; pages inherit. A fix that touches two call sites of the same domain in one commit is a smell — prefer fixing the module.
3. **Lane discipline:** HAL owns `main.rs`, equipment, `inline_equipment.rs`, `passive_hub.rs`, `passive_view.rs`, skill/passive crates and is sole official publisher; Hermes owns crafting UI, QA/verification, tools/harnesses and promotes only local preview bundles (promotion lock, never official release-gate promotion). Docs: HAL authors `docs/`; this formalization is joint (owner-directed 2026-12-17) — changes to it go through the board.
4. **Every claim of "consistent now" needs live evidence:** bundle probe (footer revision captured) + screenshots of *both* surfaces that show the domain. Boot-check-only or single-surface claims are rejected (owner rule).
5. **Known drift debt is tracked, not ignored:** board T1–T7 (`../../coordination/TASKS_BOARD_NATIVE_APP.md`, audit `../../coordination/AUDIT_FULL_APP_2026-12-17.md`).

## 6. Enforcement gates

| Gate | What it proves | Where |
|---|---|---|
| `tools/project_audit.sh <outdir>` | 11 mandatory checks (git-diff, rustfmt, python-ast, python-compilation, ruff, ty, pytest, ast-grep, source-integrity, bacon, rust-tests) | repo gate, fail-closed |
| `tools/native_qa.sh` | native display tests incl. the 5 craft gates (viewport fit, Regal endpoint, Transmute/Annul/restore, tiles/card/redo/history, drop-use-orb) | Xvfb+openbox, disposable XDG |
| Craft display suite | ring layout, drop semantics, undo/redo, history | `run-craft5.sh` harness (scratch) |
| Bundle probes | shipped-bundle behavior + footer "Release \<sha8\>" | `probe-page.sh` / `shot-probe.sh` (scratch harness) |
| Release check | full release gate incl. promotion lock | `tools/release_check.sh` (HAL) |

**Verification recipe for any "systems are consistent" claim:** probe the *shipped bundle* (not a debug build), capture the footer revision, screenshot every surface that shows the domain, and compare numbers across surfaces. That is how the gem unification was confirmed on 2026-12-17 (identical 25,195.15 / 2235–3366 on tab and overview).
