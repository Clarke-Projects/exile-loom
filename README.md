# Exile Loom

![Illustration: Exile Loom connects imported builds, a versioned catalog, and the native Linux editor.](docs/illustrations/exile-loom.svg)

**Plan, compare, and refine Path of Exile 2 builds on Linux.** Exile Loom is an unofficial desktop workbench built in Rust and GTK4. It keeps your workspaces local and shows which data and assumptions sit behind a result.

[Features](#features) · [Getting started](#getting-started) · [Project status](#project-status) · [License](#license)

## Features

| Workspace | What you can do |
| --- | --- |
| **Builds & equipment** | Keep separate builds, edit equipment and sockets by weapon set, and compare saved plans. Keep captured gear distinct from planned gear. |
| **Skills & minions** | Plan gem links, inspect supported damage components and resource costs, and see which gear, passives, or supports contributed. Exact supported results are shared across desktop views. |
| **Passive tree** | Explore the tree, draft routes, compare allocations, and record campaign rewards separately from passive points. |
| **Codex & patches** | Browse game records with source references. Pull official notes, review supported changes, and apply them in order; unsupported changes stay visible rather than being guessed. |
| **Crafting workbench** | Try supported item operations on scratch copies, inspect sourced modifiers, and replay supported recipes without editing the saved item. |
| **Loot filters** | Edit a local filter, check rules, review build-based changes, and export a copy without overwriting the original. |
| **Imports & local MCP** | Open native backups, GGG-compatible exports, and supported Path of Building 2 exports. Optionally connect a local MCP client for supported reads and reviewable proposals. |

## Getting started

**Existing preview bundle:** Open **Run Exile Loom**. The launcher reports the bundled Git revision with `./Run\ Exile\ Loom --release-info`. There is not yet a public download.

**Source development:** Use Rust 1.99 or later, GTK 4.10 or later, SQLite and libwebp development libraries, and Python 3 for the packaging and audit tools. GTK runs natively on Wayland or X11; no Electron or browser runtime is required.

The development checkout currently needs a separately obtained, hash-pinned seed catalog and related game inputs. A clean clone alone does **not** contain all prerequisites. Once the approved inputs are staged as described in the [data contracts](docs/DATA_CONTRACTS.md):

```sh
cargo xtask build-data
cargo xtask verify
cargo build --locked -p desktop
cargo run --locked -p desktop
```

See [local Linux packaging](docs/LINUX_PACKAGING.md) for private bundles and [developer checks](docs/PROJECT_AUDIT.md) before contributing.

## Project status

**Native preview, not a complete simulator.** The current local preview runs on Linux. The calculator distinguishes verified hit, resource, and minion figures from cases it cannot model. A game-data patch does not yet guarantee that every old build calculates under its original rules. Crafting odds, provider-specific imports, full controller navigation, and the Flatpak/Proton in-game filter workflow remain incomplete or unverified.

- [Architecture](docs/ARCHITECTURE.md) and [roadmap](docs/ROADMAP.md)
- [Imports and patch handling](docs/INTEGRATIONS.md) and [loot filter rule coverage](docs/LOOT_FILTER_RULE_COVERAGE.md)
- [Crafting workbench](docs/CRAFTING_WORKBENCH.md) and [local MCP setup](docs/MCP_STDIO.md)

## License

Original Exile Loom code and documentation are available under the [MIT License](LICENSE). Third-party dependencies and materials keep their own terms; see [third-party notices](THIRD_PARTY_NOTICES.md).

Exile Loom is a fan project. It is not affiliated with or endorsed by Grinding Gear Games. Path of Exile and the associated game materials belong to their respective rights holders.
