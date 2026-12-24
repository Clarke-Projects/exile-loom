# Exile Loom

![Illustration: Exile Loom connects imported builds, a versioned catalog, and the native Linux editor.](docs/illustrations/exile-loom.svg)

**Plan, compare, and refine Path of Exile 2 builds on Linux.** Exile Loom is an unofficial desktop workbench built in Rust and GTK4. It keeps your workspaces local and shows which data and assumptions sit behind a result. New here? The [how-to guide](docs/HOWTO.md) walks through every page, from your first build to GGG Build Planner interoperability.

[Features](#features) · [Gear search (regex)](#build-aware-gear-search-regex) · [Screenshots](#screenshots) · [Getting started](#getting-started) · [How to use](docs/HOWTO.md) · [Project status](#project-status) · [License](#license)

## Features

| Workspace | What you can do |
| --- | --- |
| **Builds & equipment** | Keep separate builds, edit equipment and sockets by weapon set, and compare saved plans. Keep captured gear distinct from planned gear. |
| **Build-aware gear search (regex)** | Copy a search for a single equipment slot or the entire selected loadout directly into the game’s vendor or stash search. No separate website or manual modifier selection. |
| **Skills & minions** | Plan gem links, inspect supported damage components and resource costs, and see which gear, passives, or supports contributed. Exact supported results are shared across desktop views. |
| **Passive tree** | Explore the tree, draft routes, compare allocations, and record campaign rewards separately from passive points. |
| **Codex & patches** | Browse game records with source references. Pull official notes, review supported changes, and apply them in order; unsupported changes stay visible rather than being guessed. |
| **Crafting workbench** | Try supported item operations on scratch copies, inspect sourced modifiers, and replay supported recipes without editing the saved item. |
| **Loot filters** | Edit a local filter, check rules, review and generate build-based changes, and export a copy without overwriting the original. |
| **Imports & local MCP** | Open native backups and supported Path of Building 2 exports, and exchange official GGG Build Planner `.build` files (import and export). Optionally connect a local MCP client for supported reads and reviewable proposals. |

## Build-aware gear search (regex)

**Turn the gear you plan into gear you can find in game.** Exile Loom derives paste-ready search expressions directly from your equipment, using the same search builder for planned and in-game gear and the selected weapon set.

1. Open a build in **Equipment** and select **Planned gear** or **In-game gear**, then Set I or II.
2. Select an occupied slot and click its **Copy … search** button (for example **Copy Helm search**) to look for similar items. Searches use the recorded modifier types, named uniques or known bases as appropriate.
3. For a single search across the entire loadout, click **Copy loadout search** in Equipment or Overview. Every occupied slot contributes a search criterion when the expression fits the game's limit.
4. Paste the result, including its quotation marks, into an English-language PoE 2 vendor or stash search box to highlight candidates.

The full-loadout search is a broad shortlist, not a requirement that every item match every modifier. The generator respects the 250-character search limit, reports omitted modifier lines and refuses a search that cannot represent every occupied slot. These are candidate searches, not minimum-roll filters or guaranteed upgrades. No external service, trade-site query or automatic game input is required. See [equipment loadouts](docs/EQUIPMENT_LOADOUTS.md) for the exact matching behavior.

## Screenshots

**Equipment** — the planned loadout beside live character stats; attributes, resistances, and life/ES/mana/spirit update as gear changes.

![Equipment page: planned gear grid beside character stats](docs/screenshots/equipment.png)

**Skill gems** — gem groups with their linked supports; select a gem to inspect effective level, hit range, cast rate, and mana cost.

![Skill gems page: gem groups with linked supports and the selected gem's details](docs/screenshots/skill-gems.png)

**Overview — damage** — modeled damage per gem and hit ranges, with the calculation sources one click away.

![Overview: modeled damage per gem and hit ranges](docs/screenshots/overview-damage.png)

**Passive tree** — draft routes on the official pinned graph: allocate, mark, search, and export or import routes.

![Passive tree: allocated route on the official pinned graph](docs/screenshots/passive-tree.png)

**Loot filters** — rule tools work as a tab, not dialogs: edit show/hide rules and appearance (light beam, minimap, font size), then reorder, duplicate, or delete.

![Loot filters: rule tools tab with the rules list and appearance editor](docs/screenshots/loot-filters.png)

**Overview — recovery** — recovery rates and the spirit budget alongside the gem loadout.

![Overview: recovery rates and spirit budget](docs/screenshots/overview-recovery.png)

## Getting started

**Requirements:** Rust 1.99 or later, GTK 4.10 or later, SQLite and libwebp development libraries, and Python 3 for the packaging and audit tools. GTK runs natively on Wayland or X11; no Electron or browser runtime is required.

**Install from the repository** — one command fetches and verifies the runtime dataset (a build product that ships as a checksum-verified release asset instead of living in git), builds the desktop app **and** the MCP server together, stages the runtime layout, and registers the desktop entry (replacing any earlier registration):

```sh
git clone https://github.com/Clarke-Projects/exile-loom
cd exile-loom
./tools/install.sh
```

Then launch **Exile Loom** from the application launcher.

**One menu entry by design.** When several formats are installed side by side, the app launcher shows a single "Exile Loom" entry: `install.sh` removes the legacy AppImage menu duplicate (`exile-loom.desktop`) so the repository install stays the canonical launcher, and the Flatpak export shares the app's identity (`io.github.demonmagus.Planner`), so per XDG rules it is superseded by the native entry — uninstalling the native install makes the Flatpak entry surface automatically. AppImages and Flatpaks installed through Shelly remain managed and launchable from there.

**AppImage — no build required.** A single file bundling the app, the MCP server, and the checksum-verified dataset. Download `ExileLoom-x86_64.AppImage` from the [releases page](https://github.com/Clarke-Projects/exile-loom/releases), then:

```sh
chmod +x ExileLoom-x86_64.AppImage
./ExileLoom-x86_64.AppImage
```

Shelly users can install it via *AppImage → Lokale installieren* so it is managed and uninstalled like any other package. To build it yourself **from source**: `./tools/make-appimage.sh` — on a clean clone it builds the app itself (via `tools/install.sh`) whenever the staged install is missing or older than the checkout, fetches linuxdeploy and appimagetool on first use (verified against the pinned `tools/appimage-tools.sha256`), and prints `dist/ExileLoom-x86_64.AppImage` with its SHA-256.

**Flatpak — sandboxed, manager-friendly install.** Download the release’s `ExileLoom-<version>-x86_64.flatpak` bundle from the [releases page](https://github.com/Clarke-Projects/exile-loom/releases) and install the bundle file (replace the filename if you downloaded a different version):

```sh
flatpak install --user ./ExileLoom-0.4.0-x86_64.flatpak
```

Shelly users can install it via *Flatpak → Lokale installieren* (pick the bundle file), so it is managed and uninstalled like any other package. The app runs on the GNOME runtime (`org.gnome.Platform 50`), which standard Flatpak remotes provide. To build the bundle yourself **from source**: `./tools/make-flatpak-bundle.sh` (requires `flatpak-builder` and the `org.gnome.Sdk`) — it builds the app from source when needed (same shared freshness check as the AppImage script), then stages, builds, installs to your user prefix, and prints `dist/ExileLoom-<version>-x86_64.flatpak` with its SHA-256.

**Development runs** (instead of an install):

```sh
./tools/fetch-data.sh https://github.com/Clarke-Projects/exile-loom/releases/latest/download/exile-loom-data.tar.zst
cargo build --locked -p desktop -p demon-planner-mcp
cargo run --locked -p desktop
```

The MCP server is a separate binary: without building it, the app reports "MCP executable missing" and the server controls stay disabled. `install.sh` and the build line above both handle it.

`fetch-data.sh` verifies the SHA-256 before extracting into `data/`, refuses a checksum mismatch, and never deletes an existing dataset (`--force` moves it aside). Advanced: rebuild the dataset from source with `cargo xtask build-data` + `cargo xtask verify` against the hash-pinned inputs in the [data contracts](docs/DATA_CONTRACTS.md).

See [local Linux packaging](docs/LINUX_PACKAGING.md) for private bundles and [developer checks](docs/PROJECT_AUDIT.md) before contributing.

## Project status

**Native preview, not a complete simulator.** The current local preview runs on Linux. The calculator distinguishes verified hit, resource, and minion figures from cases it cannot model. A game-data patch does not yet guarantee that every old build calculates under its original rules. Crafting odds, provider-specific imports, full controller navigation, and the Flatpak/Proton in-game filter workflow remain incomplete or unverified.

- [Architecture](docs/ARCHITECTURE.md) and [roadmap](docs/ROADMAP.md)
- [Imports and patch handling](docs/INTEGRATIONS.md) and [loot filter rule coverage](docs/LOOT_FILTER_RULE_COVERAGE.md)
- [Crafting workbench](docs/CRAFTING_WORKBENCH.md) and [local MCP setup](docs/MCP_STDIO.md)

## License

Original Exile Loom code and documentation are available under the [MIT License](LICENSE). Third-party dependencies and materials keep their own terms; see [third-party notices](THIRD_PARTY_NOTICES.md).

Exile Loom is a fan project. It is not affiliated with or endorsed by Grinding Gear Games. Path of Exile and the associated game materials belong to their respective rights holders.
