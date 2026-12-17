# Exile Loom

A **native Rust** Linux desktop rebuild of the PoE2 "Ice Plant Demon Magus" build planner — **no Electron, no web runtime**. Modular databases (one per data domain) + modular calculation units (stats / damage / minions / sustain), ported from the sibling web planner with its **verified damage numbers as golden-test oracle**.

> **Status (2026-12-16):** Native planning preview. **Builds** is the startup page, with persistent class-based workspaces and a removable Demon Magus example. The example uses the same **Delete…** confirmation as local builds; removing it does not change the pinned calculation fixture. Use **Restore Demon Magus example** to re-add the clean sample. The native Entangle calculator matches the pinned fixture. The Overview is now a single one-page document — artwork-led banner, Build Guide, Equipment with the HTML-parity 16×8 inventory silhouette (planned/captured sets kept paired), Skill Gems and an inline read-only passive tree — plus both archived HTML comparison cards (character sheet, Ghazzy reference). The Passive Tree carries verified icon atlases, a minimap and allocation filters; its mid-zoom stall is fixed (draw ≈11 ms at review size — a clean @1080p + Deck-class re-measure is still pending per the roadmap). The route-planner is now wired into the tree UI (Find routes panel, Undo/Redo with Ctrl+Z/Ctrl+Y, point-free marks, campaign-reward marker ring around the Infernalist portrait), verified by a display test and a live capture; claim-linked marker states and per-class artwork remain open. General build editing and the remaining parity gates are still ahead — see [Preview QA](docs/PREVIEW_QA.md) and the [roadmap](docs/ROADMAP.md).

- [Equipment sockets and augment provenance](docs/EQUIPMENT_SOCKETS.md)
- [Native Builds and window controls](docs/BUILD_HOME.md)
- [Passive tree viewer and art](docs/PASSIVE_VIEW.md)
- [Data contracts and verified seed inputs](docs/DATA_CONTRACTS.md)
- [Build imports, patch data, loot filters and MCP](docs/INTEGRATIONS.md)
- [Item crafting simulator plan](docs/CRAFTING.md)
- [Hermess’s original Phase 0 plan](PLAN.md) (unchanged for context; newer decisions are in the architecture)

## Run the native preview
```sh
cargo xtask build-data   # regenerate modular SQLite databases from verified sources
cargo xtask verify       # verify the generated baseline catalog
cargo test --workspace  # run Rust tests
cargo run -p desktop    # launch the native app
```

You can open a page directly with `cargo run --offline -p desktop -- --page=tree`.

The Rust desktop uses GTK4 on Wayland (or X11); the active package does not
use wgpu. Building desktop requires the system GTK4 and libwebp development
libraries. The app decodes WebP directly, without depending on GTK/GIO
discovery of WebP image plugins. The shipped header raster is generated from
the original SVG with `rsvg-convert --width 66 --height 66 assets/branding/planner.svg -o assets/branding/planner.png`.


## Sources of truth
- **Items / gems / affixes:** Pinned local catalog at `../My build/poe2-data/poe2.sqlite` (34 MB, not committed). The seed build also uses the bundled official tree. Once Cargo dependencies are cached, build and run with `--offline`.
- **Passive tree / classes:** GGG official tree export (`sources/official-tree.json.gz`, sha256-pinned, rev `73854d1d…`).
- **Reference implementation:** the web planner in `../My build/` (HAL's `generate_planner.py` + editors). Its regression-tested damage figures are the acceptance criteria for the `calc` crate.

## Toolchain
Verified on the target machine: `rustc 1.99.1`, `cargo 1.99.1`, `git 2.56.1`.

## License
TBD (decide before the repo becomes public).


## Current local preview

From this checkout, open **Run Exile Loom** (or run `./Run\ Exile\ Loom`).
It starts the last verified private bundle without invoking Cargo. The original
HTML planner and installed loot filters are not changed. The status banner above
documents the initial preview, not today's feature coverage. See
[Preview QA](docs/PREVIEW_QA.md) for what has passed and what is not ready.

For source development: `cargo build --locked --offline -p desktop` and
`cargo test --locked --offline --workspace`. `--gamepad` is an opt-in navigation
preview; full controller-only completion and physical Steam Deck are not verified.

### One launcher, one promotion path

Use **Run Exile Loom** for the released preview; close any old app window
first. The footer shows the release's Git revision. To check the active bundle
without opening a window, run:

```sh
./Run\ Exile\ Loom --release-info
```

`cargo run` is a developer build, not the released app. Developers: integrate
changes on the shared branch, leave the checkout clean, then run
`tools/release_check.sh <fresh-qa-directory>`. Do not repoint
`releases/current` or promote scratch builds by hand. The gate records the
source commit in the package, checks that the source and previously active
release haven't changed, and refuses an overlapping promotion. Release
coordination and QA evidence live in the parent `coordination/` directory.

The Exile Loom name is for the native app. Demon Magus is the optional sample build. Old launchers keep working, and app identity and XDG save locations are retained.
