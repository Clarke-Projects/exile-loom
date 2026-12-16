# Ice Plant Demon Magus — Linux-Native Build Planner

A **native Rust** Linux desktop rebuild of the PoE2 "Ice Plant Demon Magus" build planner — **no Electron, no web runtime**. Modular databases (one per data domain) + modular calculation units (stats / damage / minions / sustain), ported from the sibling web planner with its **verified damage numbers as golden-test oracle**.

> **Status:** Phase 0 — planning. The full architecture, data model (grounded in the live RePoE catalog + GGG tree export), crate layout, ETL pipeline, GUI options and roadmap live in **[PLAN.md](./PLAN.md)**.

## Quick start (once scaffolded — see PLAN.md §7)
```sh
cargo xtask build-data   # regenerate data/*.sqlite from sources/ (verifies checksums + row counts)
cargo xtask verify       # assert module counts match the source catalog
cargo run -p app         # launch the native app
```

## Sources of truth
- **Items / gems / affixes:** RePoE 1.0.0.4 catalog (`poe2.sqlite`, 34 MB — fetched, not committed; see PLAN.md §8).
- **Passive tree / classes:** GGG official tree export (`sources/official-tree.json.gz`, sha256-pinned, rev `73854d1d…`).
- **Reference implementation:** the web planner in `../My build/` (HAL's `generate_planner.py` + editors). Its regression-tested damage figures are the acceptance criteria for the `calc` crate.

## Toolchain
Verified on the target machine: `rustc 1.99.1`, `cargo 1.99.1`, `git 2.56.1`.

## License
TBD (decide before the repo becomes public).