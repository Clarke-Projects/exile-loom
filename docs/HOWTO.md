# How to use Exile Loom

A practical, page-by-page guide to Exile Loom 0.4 — the unofficial Linux workbench for planning, comparing, and refining Path of Exile 2 builds. For installation, see the [README](../README.md#getting-started); this guide assumes the app is installed and launches.

Everything in Exile Loom runs and stays on your machine: builds, edits, filters, and imported data live in a local store, and the app shows which data and assumptions sit behind every result.

## The pages at a glance

The navigation bar at the top switches between ten pages:

| Page | What it is for |
| --- | --- |
| **Builds** | Your plan library: create, import, export, duplicate, and share builds with the local MCP server. |
| **Overview** | Modeled damage per gem, recovery rates, and the spirit budget for the active build. |
| **Equipment** | Edit the planned loadout slot by slot, per weapon set, with sockets. |
| **Gear Diff** | Compare two equipment states side by side. |
| **Skill Gems** | Gem groups with their linked supports; inspect effective level, damage components, and costs. |
| **Minions** | Plan and inspect minion skills. |
| **Passive Tree** | Draft and compare routes on the official pinned tree graph. |
| **Codex** | Browse game records with source references; the *Patch archive* and *Catalog audit* tabs live here. |
| **Crafting** | The *Currency workbench* and *Raw affix pool* tabs. |
| **Loot Filters** | Edit, check, and export local loot filters. |

Navigation works with the mouse, the keyboard, and a gamepad.

## Your builds library (Builds page)

- **New build** starts an empty plan; **Copy Demon Magus** and **Restore Demon Magus example** give you the bundled reference plans to explore.
- **Import** accepts three formats:
  - *Import backup* — a native Exile Loom backup (JSON) made by this app.
  - *Import .build reference* — a GGG Build Planner `.build` file. Imports are fail-closed: anything that cannot be resolved against the pinned catalog stays visibly unresolved instead of being guessed.
  - *Import PoB 2* — a supported Path of Building 2 export.
- **Export .build** writes the official GGG Build Planner format (see [GGG Build Planner interoperability](#ggg-build-planner-build-interoperability)). **Export backup** writes the native JSON backup.
- **Delete permanently** removes a build after confirmation.
- **Proposals** lets you review agent-proposed build changes — see [Local MCP](#local-mcp-optional).

## Planning equipment and skills

- **Equipment** edits the planned loadout. Gear is tracked per weapon set (I/II), and captured (observed in game) gear is kept distinct from planned gear, so a result always shows what it was computed from.
- **Gear Diff** compares two equipment states — for example your two weapon sets, or a plan before and after an edit.
- **Skill Gems** shows each gem group with its linked supports. Selecting a gem reveals its effective level, hit range, cast rate, and resource cost, and which gear, passives, or supports contributed.
- **Overview** aggregates the plan: modeled damage per gem and hit ranges on one tab, recovery rates and the spirit budget on another. Every figure links to its calculation sources.
- **Minions** covers minion skills and their planning data.

The calculator is honest about its limits: it distinguishes verified hit, resource, and minion figures from cases it cannot model, and it reports what it cannot compute instead of inventing a number.

### Finding gear in game with regex

1. In **Equipment**, select Planned gear or In-game gear and your weapon set (I/II).
2. Select an occupied item slot and use **Copy … search** (such as **Copy Helm search**) for similar gear, or select **Copy loadout search** to search across the entire displayed loadout in one paste. Overview also provides the full-loadout search.
3. Paste into the in-game vendor or stash search box with the quotation marks intact (English client text).

The slot search uses the item's class and alternative wanted modifiers where available, or its verified unique or base identity. Numeric rolls are not minimum thresholds. The loadout search is a broad shortlist: it combines wanted modifiers and item identities across slots, reports omissions at the 250-character cap, and will not replace your clipboard if it cannot represent every occupied slot. See [equipment loadouts](EQUIPMENT_LOADOUTS.md) for details.

## Passive tree

Draft routes on the official pinned tree graph: allocate passives, mark planned points, and search the graph. Campaign reward points are recorded separately from passive points so your route stays truthful to the campaign state.

- **Export route…** saves the current allocation as a route file.
- **Import route…** loads one; imports are parsed fail-closed — malformed or unverifiable routes are rejected, never partially applied.

## Loot filters

The Loot Filters page treats rules as a tab, not dialogs:

- **Create filter** starts a new local filter; existing filters can be reordered, duplicated, or deleted.
- The **Rule tools** tab edits show/hide rules and appearance settings (light beam, minimap, font size).
- **Check rules** and **Check coverage** validate a filter against the known rule set and report gaps.
- **Review build bases** drives the build-based workflow: Exile Loom proposes filter changes derived from your builds, and you review them before anything is applied.
- **Import pasted code** or **Import XML / code file** loads existing filters (including GGG-style filter code).
- **Export copy** writes a filter file without ever overwriting your original.

Note: the in-game filter workflow (Flatpak/Proton integration) is still incomplete — see [Project status](../README.md#project-status).

## Codex and patches

The Codex page lets you browse game records with their source references:

- **Patch archive** tab: **Fetch official post** and **Pull patch notes** retrieve official notes; **Inspect historical posts** and **Import local note** cover the rest. Supported changes can be reviewed and applied in order; unsupported or unverifiable changes stay visible rather than being guessed. **Compare with baseline**, **Revert edits**, and **Select verified packaged baseline** keep patch application transparent and reversible.
- **Catalog audit** tab: audit the local game-data catalog itself — what is pinned, what changed, and what the evidence is.

A game-data patch does not automatically guarantee that every older build calculates under its original rules; the app reports per-build compatibility instead of assuming it.

## Crafting workbench

The Crafting page has two tabs:

- **Currency workbench**: try supported item operations on scratch copies, inspect sourced modifiers, and replay supported recipes — the saved item is never edited by an experiment.
- **Raw affix pool**: browse the raw affix pool the workbench draws from.

Crafting odds and some provider-specific behaviors remain incomplete or unverified; see [Project status](../README.md#project-status).

## GGG Build Planner (.build) interoperability

Exile Loom speaks the official GGG Build Planner `.build` format in both directions:

- **Import**: a `.build` file imports as a reference build. Node and gem identifiers are resolved against the pinned catalog; unresolved entries stay flagged.
- **Export**: **Export .build** writes the official format for the build you are viewing. For a native plan, equipment hints come from the selected weapon set; the other set’s equipment hints are omitted, while both verified passive scopes are retained. The status line names the exported and omitted sets, unresolved passives, unsupported gem/link rows and equipment slots without verified identifiers. The game format does not preserve item rolls or ranks. Imported references preserve their supported original hints.
### Use your exported build in the game (Linux / Steam Proton)

1. In Exile Loom, select your build and intended weapon set, then return to **Builds** and select **Export .build**.
2. Save the file in the game's `BuildPlanner` folder. Exile Loom opens an existing standard Steam/Proton folder when it can find one; otherwise choose it manually in the save dialog. Give the file a unique name, such as `My-Lich.build`.
3. Standard native Steam installation:

   `~/.local/share/Steam/steamapps/compatdata/2694490/pfx/drive_c/users/steamuser/Documents/My Games/Path of Exile 2/BuildPlanner/`

   Steam Flatpak uses this prefix instead:

   `~/.var/app/com.valvesoftware.Steam/data/Steam/steamapps/compatdata/2694490/pfx/drive_c/users/steamuser/Documents/My Games/Path of Exile 2/BuildPlanner/`

   If Steam has a custom library, use that library's `steamapps/compatdata/2694490/` directory. Create the `BuildPlanner` folder if it is missing, or let the game create it.
4. Open Path of Exile 2's in-game Build Planner and select your exported build. This displays the plan; it does not allocate points or equip items for you.

For loot filters, choose **Export copy** on Loot Filters and save the `.filter` file in the parent `Path of Exile 2` documents folder (not in `BuildPlanner`). Select that filter in the game's settings. A native Steam/Proton export and in-game load were verified; Flatpak access and other setups may require the file chooser or manual placement.

## Local MCP (optional)

Exile Loom ships a separate local MCP server binary (`demon-planner-mcp`) that exposes the same native evaluators as read-only tools, plus a reviewable proposal flow:

- `install.sh` builds and stages the MCP server together with the app. Without it, the app reports "MCP executable missing" and the MCP controls stay disabled.
- You configure your MCP client yourself (stdio, absolute path to the binary) — the app never installs or registers a client automatically. The full tool list and configuration example live in [docs/MCP_STDIO.md](MCP_STDIO.md).
- In **Loot Filters**, **Grant MCP copy** creates a separate managed filter copy for MCP, **Load MCP copy** loads it, and **Revoke MCP copy** removes its grant. In **Builds**, **Proposals** lets you approve or reject agent-proposed changes. Build-only automatic approval is optional; filter proposals always require explicit approval. MCP reads never mutate builds.

## Your data

Builds and edits are stored in a local SQLite database in your user data directory. For portable copies use **Export backup** (native JSON). There is no cloud sync and no account; the only network features are the explicitly user-triggered ones (fetching official patch posts).

## What Exile Loom is not

- **Not a complete game simulator.** It is a native Linux planning workbench; the calculator distinguishes verified figures from cases it cannot model.
- **Not affiliated with Grinding Gear Games.** Exile Loom is an unofficial fan project. Path of Exile and its game materials belong to their respective rights holders.
- **Incomplete or unverified areas** (current status): crafting odds, provider-specific imports, full controller navigation, and the Flatpak/Proton in-game filter workflow.

## Learn more

- [Imports and patch handling](INTEGRATIONS.md) · [local MCP setup](MCP_STDIO.md)
- [Loot filter rule coverage](LOOT_FILTER_RULE_COVERAGE.md) · [crafting workbench](CRAFTING_WORKBENCH.md)
- [Passive tree view](PASSIVE_VIEW.md) · [equipment loadouts](EQUIPMENT_LOADOUTS.md) · [saved build comparison](SAVED_BUILD_COMPARISON.md)
- [Data contracts](DATA_CONTRACTS.md) · [architecture](ARCHITECTURE.md) · [roadmap](ROADMAP.md) · [developer checks](PROJECT_AUDIT.md)