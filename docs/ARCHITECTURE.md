# Exile Loom: architecture
Status: proposed implementation baseline, 2026-12-16. [Hermess’s initial plan](../PLAN.md) is preserved. Use this document and [the roadmap](ROADMAP.md) for the next implementation. The existing offline planner remains usable and unchanged.

**Open native parity work:** [Equipment tooltips and stats, Codex artwork and item-type sorting, database coverage, Passive Tree UI, minion stats, and Spectre catalog](NATIVE_PARITY_TASKS.md).

## 1. Product and toolkit
A compiled Rust Linux desktop app. No Electron, Tauri, WebKit, WebView, browser renderer, HTML/JS UI, background web server, account, or internet dependency for editing and calculations. Network use is an explicit action for imports or updates. Support multiple saved builds grouped by class; each build revision has a single composed gear + gems + tree + campaign + explicit weapon-set input. Planned, in-game and reference builds remain separate; comparisons never change the selected build.

**Choose GTK4 through gtk-rs for the first implementation.** Use native file chooser/portals, actions, keyboard navigation, accessible labels, virtualized lists, system theming and native widgets. The branded dark palette uses a GTK widget style provider only (no web runtime or HTML styling). Keep libadwaita optional; test KDE Plasma as well as GNOME. Use a GTK DrawingArea and Cairo initially for the tree; cache layout geometry and textures, cull nodes/edges outside the view, spatial-index hit testing, draw in layers, and provide a keyboard-accessible node list/inspector. Profile real zoom/pan before replacing the painter with lower-level GSK primitives. egui/eframe is the fallback to investigate only if the GTK spike misses acceptance after profiling; renderer choice cannot affect data or calculations. See [gtk-rs](https://gtk-rs.org/gtk4-rs/stable/latest/book/) and [DrawingArea](https://gtk-rs.org/gtk4-rs/stable/latest/docs/gtk4/struct.DrawingArea.html). Local prereqs observed: Rust 1.99.1, GTK 4.24.2, libadwaita 1.10.0, SQLite 3.55.0; these are workstation versions, not minimum supported versions. Verify minimum versions in the packaging job.

## 2. Cargo workspace and dependency direction
| Crate | Owns |
|---|---|
| `domain` | Stable, typed IDs; build, item, skill, passive and modifier types; units; diagnostics; catalog traits |
| `catalog` | Read-only SQLite repositories for each domain; immutable release snapshots; search index; validation |
| `calc` | Pure build validation and evaluation; no SQLite, UI, HTTP, or hidden mutable state |
| `builds` | Revisioned profile/filter drafts and backups; transactional repository and schema migrations |
| `filters` | Lossless parser, lint/compiler, simulator and build-to-filter recommendations |
| `crafting` | Pure item/currency transitions, supported roll distributions and recipe analysis; [full crafting plan](CRAFTING.md) |
| `imports` | File/code decoders; shared intermediate representation; optional approved provider adapters |
| `patches` | Patch archive, extracted claims, reconciliation and release promotion/rollback |
| `app-core` | Explicit use cases; opens a pinned snapshot, composes revisions, runs calculations; command validation |
| `desktop` | GTK widgets, actions, dialogs and tree canvas; renders app-core results |
| `mcp` | Separate optional Rust stdio binary; typed app-core calls, no GTK or browser dependency |
| `xtask` | Build and verify catalogs, replay fixtures, stage releases and artifacts; Cargo alias defined in workspace |

The dependency direction is desktop/mcp/xtask → use cases → domain, pure calculators and repositories. Calculators consume typed facts; stores never call the UI, engine or MCP. Use modules and database files for content domains, not one Cargo crate for every table. Compile SQLite via a pinned dependency or require a verified distro minimum; use the same release schema in both. Commit lockfile and toolchain pin; make fixture tests runnable without GTK.

**First implemented use case:** `app-core::gear_diff` validates the selected
slot and exact source/target plan inputs, replaces only that slot, and returns
headless player, resource, and uncapped/effective resistance reports. GTK
renders that result; captured sets remain evidence-only. This is the first
migration, not a claim that every screen or MCP tool now uses app-core.

## 3. State, UI and storage
- Immutable game datasets in XDG data; build revisions, notes, campaign state, filters and settings in a separately migrated writable SQLite DB. Cache downloads/thumbnails in XDG cache. A local install ships a working baseline; later updates do not imply app updates. Keep preferences/window state separate from build calculations.
- A build header stores stable UUID and class; a revision records parent, selected ascendancy, character inputs, two actual weapon sets, explicit node scopes, jewels, gear with exact/rolled/unknown values, gem instances and links, campaign choices, notes and dataset ID. Class change creates a copy and runs a migration review, not an edit that leaves unreachable nodes. Create, duplicate, rename, archive/restore and export/import backups. Autosave committed commands transactionally; undo/redo creates or selects revisions without losing history. Concurrent UI/MCP proposals carry expected revision to prevent stale writes.
- The bundled Demon Magus input is a regression fixture and an optional library example, not a mandatory workspace. Confirmed deletion clears only its local workspace state and any capture overlays; it does not change the pinned input, calculated fixtures, or other builds. The deletion is persisted and the sample is only re-added explicitly. Closing the last workspace leaves no active build; build-scoped panels must render an honest empty state rather than a different build’s results.
- UI layout: build library → Overview → Equipment/Equipment Diff → Skill Gems → Passive Tree → Character Stats/Sustain → Progression → Codex and Audit → Filters. Keep game patch and build identity visible. Gear Diff exposes (1) exact source/target affixes and (2) result of one swap with the rest of the revision fixed. Include gem and gear requirements, actual slot artwork/sockets, exact hover/focus descriptions and unrecorded-data labels. Progression shows socketed augments only where documented; no borrowing from reference gear.
- Run downloads, ETL, search and calculations in worker tasks. GTK stays on its main thread; present only a result tagged with the still-current revision, weapon set and dataset. Focus, hover, ordering and menu toggles do not affect calculations. Cache immutable queries and invalidate by snapshot ID, full calc input and engine revision.

## 4. Calculation contract
`evaluate(snapshot, build_revision, selected_weapon_set, explicit_context) -> report`. Context can be supplied for distinctly named conditional detail or raw boss calculations; it cannot silently alter canonical tooltip, gear diff, or saved revision. Trace each subtotal to modifier ID, item/node/gem instance, scope, operator, eligibility and pre-display raw value; unknown, unsupported and zero are different states. One native modifier becomes one typed effect or a diagnostic, not display-text regex in the calculation path. UI must not add independent damage reported by multiple skill parts without a verified cadence/overlap model.

| Module | Required checks |
|---|---|
| `stats` and `requirements` | Base attributes/class/rewards, local vs global, slot/set scope, gear and weighted gem requirements, raw and capped resistances, ES and other defenses; verify numeric and label units |
| `damage` | One result per skill part; typed damage, base ranges, gained-as vs conversion, add/more buckets, edge order and rounding, cast/crit, hit vs tooltip vs sustained; enemy mitigation only in named context |
| `minions` | Minion levels/registry and speed per action; isolate player modifiers and minion supports; show Magus socketed spell output per cast/hit, never use summon time as repeat cadence; roster counts/uptime explicit |
| `mana_es` | Mana regeneration vs other recovery; cost and cast rate, continuous spend and time to empty; Lavianga flask separate; ES recharge rate and delay separate from ES regeneration |
| `spirit` | Local sceptre Spirit applied once; global Spirit, Beidat conversion/order, passive sources; separate flat reservations, type-specific efficiencies and unknowns |
| `ailments` and `defence` | Build-up, chill, freeze and Presence area not radius; conditional armour break and shatter separate from baseline; no target or behaviour fabricated |
| `validation` and `diff` | Equip legality, gem/support restrictions, weapon-set paths and budgets, passive/ascendancy classes, deterministic deltas, exact source coverage |

Ordering is documented per mechanic with source evidence. Avoid forced equality by artificial scaling: an inherited number changes only with a reviewed correction, old/new trace and independent evidence. Release tests compare exact integer outcomes; use declared tolerances for internal floating values and compare formatted outputs at the documented rounding boundary. Existing planner and PoB2 are independent comparison points where meaningful, not unconditional proof of in-game behavior.

## 5. Packaging and trust
First local package: desktop launcher, icon, appdata entry point and offline baseline. Test native Wayland and X11 or XWayland as supported, keyboard and AT-SPI, high DPI and lower-resolution layouts. Test on CachyOS/KDE and a GNOME desktop. Start with a local binary; evaluate Flatpak after import/export and Proton-folder access pass via the file portal. No permission for broad home access by default. Private local project only; source/code/data/art redistribution and trademark/license review before publishing or bundling third-party data. Keep generated binaries and game data out of git; use reproducible source manifests. No uptime claims, unsigned silent updates, or credentials in logs or project files.

## 6. Steam Deck and handheld compatibility
Full Steam Deck compatibility is a first-class owner requirement, not an afterthought of desktop Linux. Support SteamOS (Arch, Gamescope/KWin session) alongside desktop GNOME and KDE. The handheld profile is a 7″ 1280×800 touch display with a 4-core Zen 2 APU and 8-CU GPU, and no discrete GPU is assumed: software rasterization is a realistic rendering path (a Vulkan layer can be absent — e.g. a skipped overlay/LSFG-style layer), so per-node draw cost must stay low enough to run comfortably on that fallback. Requirements: controller-first navigation of every page — extend the keyboard-only critical-path gate to gamepad; touch targets ≈ 48 px or larger; responsive layout with no overflow at 1280×800; the performance budget (warm load ≤ 2 s, tree pan/zoom p95 ≤ 16.7 ms) measured on Deck-class hardware and not only the dev workstation; Flatpak preferred for SteamOS (portal sandbox) with AppImage and .deb for desktop; loot-filter game-directory access through the file portal, never broad home access by default; editing and calculation offline-first, with network only for explicit import or update. Acceptance gate: the full create/import → edit → calculate → export-filter flow completes on a Deck-profile session (physical device or documented VM), controller-only, at 1280×800, offline, within the performance budget. Full table and rationale: [Master Plan §6](../PLAN.md).
