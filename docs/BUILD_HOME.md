# Native Builds and window chrome

The app starts in **Builds**. Search and filter by class; create an empty build for a playable class and optional compatible ascendancy; open, duplicate, rename, archive and restore local records. The protected Demon Magus row is not archived or renamed. A duplicate holds its own saved copy of the bundled input JSON (raw values, not calculated totals); a later change to the bundled plan does not rewrite it. Opening a record selects its Overview, gear, gems and passive tree together. New builds deliberately contain no items, skills or allocations. Build editing and migration/import/export across applications are not shipped in this slice.

Records and selected ID persist in SQLite under XDG data. A copied plan gets its own socket worksheet file; the original worksheet is left in place. The original HTML app still uses its separate browser storage. The database refuses unknown schemas and initializes a read-only UI fallback rather than rewriting the file. The class list comes from the pinned offline projection, with placeholder/non-playable classes omitted.

The caption remains a draggable GTK header bar. Minimize, Maximize/Restore and Close are explicit GTK buttons with vector paths (independent of icon theme), accessible names and tooltips. Maximize/Restore follows the window state reported by the compositor, including changes made outside the app. No browser shell. GTK 4.10 or later is required by the accessible control bindings.

## QA
- `cargo test --offline --workspace`: stores, pinned snapshots, class validation, selection/archive/restore, negative schema test, canonical calculator and passive projection.
- `tools/window_qa.sh`: checks actual X11 clicks and EWMH maximize, restore, minimize and close. Opt-in `BUILD_FLOW_QA=1` also creates a blank build through the native dialog in disposable XDG data.
- `tools/visual_qa.sh`: seven page captures and a compact layout check on a private X display, never the active desktop.
- `cargo test --offline -p desktop native_titlebar_actions -- --ignored`: tests the native action buttons against a running compositor.

## Current local workflows

The checkpoint above describes the first read-only screen. Current editable
native drafts can set a character level, equip exact base/unique templates or
validated ordinary workbench results, maintain independent weapon pairs, and
save skill groups and compatible supports. The tool does not invent the rolls
of a unique template or use the Demon Magus combat fixture as another class's
damage model. A copied Demon Magus plan has separate verified roll, Entangle
link and rune editing. Campaign claims remain explicit.

Native backups preserve the supported workspace and per-build test log. Exact
GGG-compatible files and PoB 2 exports are imported as reference profiles, not
promoted to the active build. Unknown or invalid content is not guessed.
The archive is reversible; archive/restore does not touch the live game or HTML.

## Gem edits in the current plan

**Skill Gems → Planned gems** saves to the current build, including the built-in
Demon Magus plan. The shipped seed stays untouched; its editable local links
are saved under the same plan and included in its explicit exports. Creating a
separate build still requires **Duplicate** or **New**. Captured builds and
imported references are not edited through the planned picker.

Demon Magus's five planned sockets accept eligible socketed spells and supports.
Pick the gem type for a socket or use **Clear socket**, then fill the empty
position. For ordinary planned groups without a recorded cap, empty planned
positions are shown up to five; this is not a readout of in-game unlocks.
The support picker includes released game/catalog rules, individual effect and
minion-action tags, compatible linked spells, and actual support-family
exclusions. A valid socket does not imply a verified damage formula.
