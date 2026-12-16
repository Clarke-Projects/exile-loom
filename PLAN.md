# Linux-Native Build Planner — Architecture & Detailed Plan

**Project:** "Ice Plant Demon Magus" build planner, rebuilt as a **Linux-native Rust desktop app**.
**Location:** `/home/burstcachyhtpc/Schreibtisch/Project Demon Magus/Linux app/` (local git repo — to be backed by a real remote later).
**Status:** Planning (Phase 0). **Author:** Hermes, 2026-12-16, grounded in the live catalog + GGG tree export + the existing web planner.
**Toolchain verified on this machine:** `rustc 1.99.1`, `cargo 1.99.1`, `git 2.56.1`.

---

## 0 · Goal & thesis

Port the current single-file web planner (`My build/DemonMagus_BuildPlanner.html`, 2.1 MB, 13 tabs) into a **modular, compiled, native Linux application in Rust** — no Electron, no web runtime, no HTML/CSS/JS. The rebuild is a **modularization + native port**, *not* a from-scratch rewrite: it reuses the same authoritative data sources and re-implements the **same verified calculation formulas** the web planner already validated (so numbers stay trustworthy and parity is testable).

**Non-negotiables (owner):** Rust · full Linux desktop app · **no Electron / no web tech** · modular databases (one per data domain) · modular calculation units (stats, damage, minions, …).

---

## 1 · Current state (the reference we port from)

| Asset | What it is | Reuse for the app |
|---|---|---|
| `My build/poe2-data/poe2.sqlite` (34 MB, RePoE 1.0.0.4) | Offline catalog: `entries` 24,714 · `base_pool` 2,114 · `pool_mods` 102,627 | **Source of truth** for all item/gem/affix DBs |
| `My build/passive-tree/official-tree.json.gz` (568 KB, GGG export, sha256-pinned rev `73854d1d…`) | 5,593 nodes · 12 classes · 2,046 groups · ascendancy data | **Source of truth** for tree + class DBs |
| `My build/skill-editor/skill-damage.json` | 82 spell-hit records (pinned RePoE) | Gem level-growth curves |
| Web planner (HAL's `generate_planner.py` + editor JS) | 13 tabs; verified damage (Entangle Fissure **25,195.15** @ eff-L28); PoB2-formula fidelity (pinned v0.26.0 `CalcOffence.lua`); `equipment-diff.js`; deterministic single-build composition | **Behavioral spec + golden-test oracle** for the calc modules |

---

## 2 · Data architecture — modular databases

### 2.1 Source-of-truth schema (measured, not guessed)

`entries` is classified by two columns:
- **`kind`**: Modifiers 18,697 · Base items 3,474 · Supports 708 · Skills 595 · Uniques 517 · Augments 318 · Reference data 308 · Spirit gems 49 · Other gems 48.
- **`category`**: Prefix 3,074 · Suffix 2,820 · Active 697 · Support 637 · item types (Body Armours 448, Helmets 319, Gloves 243, Boots 223, Rings 72, Amulets 59, …).
- **`base_pool`** maps each base item → affix pools; **`pool_mods`** carries `(pool_id, mod_id, generation ∈ {prefix, suffix}, family, required_level)`.

Tree (`official-tree.json.gz`) top-level keys: `tree`("Default"), `classes`(12), `groups`(2,046), `nodes`(5,593), `skillOverrides`(324), `jewelSlots`, bounds. Node flags measured: `isNotable` 1,326 · `isKeystone` 38 · `isMastery` 435 · `isJewelSocket` 67 · `isGenericAttribute` 305 · `isAscendancyStart` 36 · `ascendancyId` on 676 nodes (3 ascendancies per class).

### 2.2 Module breakdown (owner's list, refined against the data)

| # | Owner's module | Crate | Grounded in | Note |
|---|---|---|---|---|
| 1 | base itemtypes | `db-base-items` | `kind=Base items` (3,474) + item-type categories | base id, name, reqs, sockets, armour/ES values |
| 2 | uniques | `db-uniques` | `kind=Uniques` (517, e.g. `unique:110` Bones of Ullr) | unique mod set + base |
| 3 | affixes | `db-affixes` | `category=Prefix/Suffix`, `pool_mods.generation` | **see refinement A** |
| 4 | suffixes | *(merged into `db-affixes`)* | — | **refinement A** |
| 5 | skill gems | `db-skill-gems` | `kind=Skills`/`category=Active` (595/697) | + level-growth from `skill-damage.json` |
| 6 | support gems | `db-support-gems` | `kind=Supports`/`category=Support` (708/637) | |
| 7 | passive tree nodes | `db-passive-tree` | `nodes` (5,593) + flags | **see refinement B** (stat/medium/big = small/notable/keystone) |
| 8 | per-class layouts | `db-class-layouts` | `classes`(12) + `ascendancyId` + start nodes | **see refinement C** (overlay, not duplicate trees) |
| +9 | *(add)* base↔affix pools | `db-base-pools` | `base_pool` 2,114 + `pool_mods` 102,627 | **essential** — which affixes roll on which base, with ilvl gates |
| +10 | *(add)* spirit gems | *(in `db-skill-gems`)* | `kind=Spirit gems` (49) | this build reserves Spirit heavily |

### 2.3 Refinements (evidence-based — please confirm)

- **A · "affixes" vs "suffixes" is a redundant split.** In RePoE an *affix* **is** a prefix or a suffix (`pool_mods.generation`). Suffixes are a *subset* of affixes, so "one DB for affixes + one for suffixes" double-counts. **Proposal:** a single `db-affixes` crate with `prefix`/`suffix` as a tagged dimension (matches the data). If you truly want two files, the clean split is **`db-prefixes` + `db-suffixes`** — not "affixes + suffixes."
- **B · Tree node "stat / medium / big" maps to real flags.** small/stat nodes = ordinary nodes (+ `isGenericAttribute` for the 305 attribute nodes); **"medium" = notable** (`isNotable`, 1,326); **"big" = keystone** (`isKeystone`, 38). Mastery (435) and jewel-socket (67) are further flags. **Proposal:** one `db-passive-tree` crate storing all nodes with a `node_type` dimension (small/notable/keystone/mastery/jewel) rather than separate DBs — the graph (`out`/`in`), `groups`, and coordinates live together.
- **C · "Each player class regarding layouts" is an overlay, not 12 trees.** The passive tree is **one shared graph** (5,593 nodes). The 12 classes differ by **base attributes + start node + 3 ascendancy layouts** (`ascendancyId` = `Witch1/2/3`, `Druid1/2/3`, …). **Proposal:** `db-class-layouts` stores per-class base str/dex/int, start node, and the ascendancy node-sets — *not* duplicated copies of the whole tree.
- **D · Added `db-base-pools`** (owner's list omitted it): without the base↔affix pool mapping (2,114 bases × 102,627 pool-mod rows, with `required_level` gates) the gear planner can't know which affixes are legal on which item. This is the backbone of "best-in-slot" logic.

### 2.4 Storage choice per module

Each `db-*` crate owns its data as a **SQLite file** (rusqlite/sqlx), generated by the ETL and **embedded or bundled** with the app. Rationale: the source is already SQLite; per-module DBs match the owner's "one for X" model; SQLite gives queryability + integrity with zero server. (Alternative: compile to `bincode`/`rust-embed` for speed — decide in §10.)

---

## 3 · Data pipeline (ETL)

A Rust **`xtask`** binary (`cargo xtask build-data`) regenerates every module DB from the sources:
1. Read `poe2.sqlite` → partition `entries` by `kind`/`category` → write `db-base-items`, `db-uniques`, `db-affixes`, `db-skill-gems`, `db-support-gems`; copy/reshape `base_pool`+`pool_mods` → `db-base-pools`.
2. Read `official-tree.json.gz` (verify the **decompressed** JSON sha256 = `765bcfa6…` before trusting — the `.gz` *wrapper* hash varies with gzip mtime, so pin the content, not the archive; see `sources/CHECKSUMS.sha256`) → `db-passive-tree` (nodes+graph+groups), `db-class-layouts` (classes+ascendancies).
3. Read `skill-damage.json` → attach level-growth curves to `db-skill-gems`.
4. **Verify counts** against the source (e.g. Uniques = 517, Notables = 1,326, Keystones = 38) and fail the build on drift.

The 34 MB `poe2.sqlite` is **not committed** (see §8); the ETL fetches it (script or LFS) or reads it from a pinned path.

---

## 4 · Calculation modules (the trust core)

One `demonmagus-calc` crate, modular sub-units (owner: "calculations — stats, damage, minions, and so on"):

| Sub-module | Responsibility | Fidelity target |
|---|---|---|
| `calc::stats` | attribute/life/ES/mana/spirit aggregation, resists, armour/evasion, from gear+tree+gems | web planner `character-stats.js` |
| `calc::damage` | offence: hit, more/inc, conversion, penetration, crit, **tooltip-vs-expected-hit** | **PoB2 v0.26.0 `CalcOffence.lua`** (already pinned by HAL) |
| `calc::minions` | roster DPS (Magus / Frost Mage / Brute), minion gem levels, recent-hit mods | HAL hybrid-minion model |
| `calc::sustain` | Mana/s regen-vs-spend + headroom, Spirit reservation budget | HAL retune numbers (249/147/102 Spirit, 149.08 Mana/s) |
| `calc::requirements` | gem/item requirement gating (level/str/int) | catalog `weights` + PoB2 formula |
| `calc::freeze` *(optional)* | freeze buildup, chill, shattering, armour-break | tree + gem data |

**Golden-test parity (the key quality gate):** the web planner has **verified, regression-tested numbers** (Entangle Fissure **25,195.15**, sustain **9,517.20**, Physical Mastery **11,619.56**, spell-crit **12,390.68**, Raxx reference **64,646.20**, and the controlled single-change matrix). These become **fixture tests** the Rust calc must reproduce exactly. This turns "is the port correct?" into an automated check, not an opinion.

---

## 5 · GUI — native Rust (decision needed)

**Hard constraint honored:** every option below is a **compiled native Rust app — no browser, no WebView, no HTML/CSS/JS.** (This rules out Tauri, Dioxus-desktop, and any WebView wrapper.)

| Option | Model | Fit for this app | Trade-off |
|---|---|---|---|
| **egui / eframe** ⭐ recommended | immediate-mode, wgpu/glow | Ideal for **data-dense** tools (tables, gear grid, gem lists, DB browser); fast to build; custom 2D painting for the tree canvas; mature, huge community | Immediate-mode; GPU-rendered (still 100% native, *not* web) |
| **iced** | retain-mode (Elm architecture) | Clean state model; good for structured apps; wgpu | Tree canvas + dense tables take more boilerplate |
| **GTK4 via `gtk-rs`** | true native toolkit (C bindings) | Deepest **Linux-desktop integration** (native theming, AT-SPI accessibility, GNOME/KDE feel) | Most complex; custom widgets (tree canvas) drawn via Cairo — more work |

**Recommendation: egui/eframe** for speed-to-parity on a data-heavy planner, with the tree canvas as a custom `egui` painter widget. If "feels like a real Linux app" (native theme/accessibility) outranks development speed, choose **GTK4-rs**. **This is decision §10-1.**

**UI components** (shared `demonmagus-ui` crate): gear-slot grid + affix inspector, **gear-set diff** view (port `equipment-diff.js` — our unique feature), gem list + socket/order editor, passive-tree canvas (pan/zoom/allocate, class+ascendancy layouts), calc panels (stats/damage/minions/sustain), DB browser, upgrade-path panel (read-only, from `upgrade-path.json`), loot-filter view.

---

## 6 · Workspace / crate layout

```
Linux app/
├── Cargo.toml                  # workspace root
├── PLAN.md  (this file)   README.md   .gitignore
├── crates/
│   ├── app/                    # binary: eframe/egui (or gtk) entry, windows, tabs
│   ├── data-model/             # shared types: Item, BaseItem, Unique, Affix, Gem, SupportGem,
│   │                           #   TreeNode, NodeKind, Class, Ascendancy, CalcInputs/Outputs
│   ├── db-base-items/          # §2.2 #1
│   ├── db-uniques/             # #2
│   ├── db-affixes/             # #3 (+prefix/suffix dimension)  [refinement A]
│   ├── db-skill-gems/          # #5 (+ growth curves, + spirit gems)
│   ├── db-support-gems/        # #6
│   ├── db-passive-tree/        # #7 (nodes+graph+groups)        [refinement B]
│   ├── db-class-layouts/       # #8 (12 classes + ascendancies) [refinement C]
│   ├── db-base-pools/          # +9 (base↔affix pools, ilvl gates)
│   ├── calc/                   # §4 (stats/damage/minions/sustain/requirements[/freeze])
│   ├── ui/                     # §5 shared widgets (gear grid, diff, tree canvas, panels)
│   └── xtask/                  # §3 ETL: `cargo xtask build-data`, `cargo xtask verify`
├── data/                       # GENERATED module DBs (gitignored — §8)
├── sources/                    # pinned inputs: tree export (committed), fetch script for poe2.sqlite
└── tests/
    └── fixtures/               # golden calc tests from web-planner verified numbers (§4)
```

---

## 7 · Build & run

- `cargo xtask build-data` → regenerates `data/*.sqlite` from `sources/` (verifies source checksums + row counts).
- `cargo xtask verify` → asserts module counts vs source (Uniques 517, Notables 1,326, Keystones 38, pools 2,114/102,627).
- `cargo run -p app` → launches the native app.
- Packaging (later): plain binary first; then **AppImage / Flatpak / .deb** for Linux distribution.

---

## 8 · Git strategy (local now → real remote later)

- **Done:** `git init` in `Linux app/` (branch `master`; rename to `main` when adding the remote).
- **Commit now:** `PLAN.md`, `README.md`, `.gitignore`, the **568 KB tree export** (`sources/official-tree.json.gz`, checksum-pinned), and (once scaffolded) the workspace.
- **Do NOT commit:** the **34 MB `poe2.sqlite`** and generated `data/*.sqlite` (gitignored). For the "real git" later, choose one: **(a)** git-LFS for the source DB, **(b)** a `sources/fetch-data.sh` that downloads RePoE 1.0.0.4 + verifies sha256, or **(c)** commit it if the host tolerates 34 MB. *Recommend (b) — reproducible + repo stays small.* Decision §10-4.
- **Identity:** no global git identity exists; I'll set a **repo-local placeholder** for the first commit — **replace with your real name/email before pushing** (`git config user.name/user.email`).

---

## 9 · Phased roadmap

| Phase | Deliverable | Exit criterion |
|---|---|---|
| **0 · Repo + plan** *(this step)* | dir, local git, PLAN/README/.gitignore, first commit | repo initialized, plan committed |
| **1 · Data layer** | `xtask` ETL + all `db-*` crates | `cargo xtask verify` passes (counts match source) |
| **2 · Calc layer** | `calc` crate (stats/damage/minions/sustain) | **golden tests reproduce 25,195.15 / 11,619.56 / 9,517.20 / 12,390.68** |
| **3 · GUI MVP** | `app` shell (egui or GTK): gear grid + gem list + calc panels, loads the planned build | renders the canonical 25,195.15 build read-only |
| **4 · Tree canvas** | passive-tree widget: pan/zoom/allocate, class + ascendancy layouts | allocate the Plant+Magus route, see Shattering cluster |
| **5 · Parity** | gear-set diff, upgrade-path panel, loot-filter, DB browser, Test Queue | feature-parity with the 13 web-planner tabs |
| **6 · Polish + package** | theming, a11y (alt/labels from the UI pass), AppImage/Flatpak | installable Linux app |

---

## 10 · Open decisions (owner)

1. **GUI framework:** egui/eframe (⭐ recommended, fastest to parity) vs iced (retain-mode) vs GTK4-rs (deepest native-Linux integration, most work)? *All are native Rust — none uses web tech.*
2. **Affix DB:** single `db-affixes` with prefix/suffix dimension (recommended) vs separate `db-prefixes`+`db-suffixes`? (Refinement A.)
3. **Tree/class storage:** single `db-passive-tree` + `db-class-layouts` overlay (recommended) vs splitting nodes by size (small/notable/keystone)? (Refinements B & C.)
4. **Source DB in git:** fetch-script (recommended) vs git-LFS vs commit the 34 MB?
5. **Storage format:** SQLite per module (recommended, queryable) vs compiled `bincode`/embedded (faster, less flexible)?
6. **Scope first:** GUI MVP on the canonical planned build (recommended) vs full 13-tab parity before any UI?
7. **ETL language:** Rust `xtask` only (single-language, recommended) vs reuse the existing Python `generate_planner.py` as a data step?

---

## 11 · Relationship to the web planner & HAL

The web planner (`My build/`, authored by HAL) stays the **reference and behavioral spec**. This native app is a **port + modularization**: same data sources, same verified formulas (locked by golden tests), same deterministic single-build composition. HAL's calc work (PoB2 fidelity, controlled-test numbers) **is** the acceptance criteria for `calc`. The UI-quality findings (gear-diff, dual-active-state bug, a11y) carry over as design notes. Nothing here changes the web planner — it remains usable in parallel.

---

### Appendix · Verified data anchors (2026-12-16)
- Catalog: `entries` 24,714 · `base_pool` 2,114 · `pool_mods` 102,627 · kinds/categories as in §2.1.
- Tree: 5,593 nodes · 12 classes · 2,046 groups · notables 1,326 · keystones 38 · masteries 435 · jewel-sockets 67 · attribute nodes 305 · ascendancy nodes 676 (3/class) · sha256-pinned rev `73854d1d…`.
- Toolchain: rustc/cargo 1.99.1 · git 2.56.1 · `poe2.sqlite` 34 MB · tree export 568 KB.
- Golden numbers (web planner, HAL-verified): Entangle Fissure 25,195.15 @ eff-L28 · sustain 9,517.20 · Physical Mastery 11,619.56 · spell-crit 12,390.68 · Raxx ref 64,646.20.