# Native preview QA · 2026-12-16
Working vertical slice: Rust workspace with GTK4 desktop, catalog repository, xtask and standalone crafting weight primitives. The original HTML planner and its databases were not edited.

- Native desktop opened in a graphical session on the target CachyOS workstation. The smoke sequence visited Codex, Passive Tree and Crafting. Keyboard/node alternatives and packaged distribution are not complete.
- Seed ETL verified pinned source hashes, generated and verified 11 separate read-only module files via a staged manifest. Tree topology is currently in a single seed DB; node-class modules and one module per class remain scheduled, not implemented.
- Cargo tests passed offline. Crafting primitives tested missing/zero weights, exact bucket boundaries and overflow. No source-specific probability assertions.
- Desktop smoke checked Entangle, Cold Attunement and the official positioned tree. Exact Clasped Sceptre pool membership returned 76 candidates at item level 38 and 150 at level 84. These are candidate counts only, not probabilities or full legal outcomes for a particular currency/item state.
- Vulkan overlay and GTK scrollbar-theme warnings appeared on this desktop; the window rendered and the smoke run exited successfully. No broader distro or accessibility claims.
- First continuation: add the canonical Demon Magus build revision and read-only gear/gem/tree composition, then port and compare the stats/damage/minion engine. The old planner's numeric acceptance target is not a native result yet.

## Parallel data-layer work
The sibling root-level `data-model/` and `xtask/` drafts were left untouched. The runnable workspace currently selects `crates/xtask` and publishes its own immutable baseline directory. Before splitting the graph into per-node-kind and per-class files, reconcile the other draft's tree classification and ETL with this verified release layout; do not keep two active generators.

## Current private release gates

The first checkpoint above is historical. The display warnings reproduced on
this workstation now have scoped fixes: planner GTK sliders use explicit
positive geometry, and the default process avoids Vulkan when the host injects
the broken LSFG layer. Explicit renderer selections are preserved.

Run `tools/release_check.sh /tmp/native-release-qa` with private Openbox/Xvfb and
local KWin dependencies available. This runs the offline Rust/catalog/MCP
matrix, GTK theme and interaction tests, real private Wayland, a 1080p and a
wider-zoom frame trace, then the relocated package smoke. Conditional
`PROFILE_SWITCH_QA=1` checks repeated real class-profile switches in an
in-memory library. Preview publication changes only the project's verified
launcher target. A failed gate does not replace the previous preview.

There is no full class-combat parity, physical Steam Deck sign-off, unattended
patch activation or complete external planner adapter guarantee. The HTML
planner is retained as a reference and fallback.

## Addendum · 2026-12-16 afternoon gates (bundles 14:25–15:39)

- **Verified bundle (at time of writing):** `20261216T143928Z-759524`. `releases/current` has since moved to HAL's promotion (`20261216T160546Z-883748`); the gate numbers below belong to the 14:39 bundle. Full native release gate passed: 132 workspace tests, both Overview GTK regressions, four GTK themes, X11/Wayland, both tree-performance sweeps and the relocated-package smoke. Final captures were taken through the project launcher (`native-linux-verification-2026-12-16/overview-one-page/`, `…/overview-equipment-silhouette/`).
- **One-page Overview:** follows the owner's screenshot reference — Build Guide, Equipment (exact 16×8 HTML inventory geometry, measured from panel width), Skill Gems with a dedicated selected-gem panel, and an inline read-only tree that fits the plan's allocated path. The earlier 14:50 review defects are addressed by design: explicit planned/captured column headers, screenshot Ward no longer treated as a calculated aggregate, planned-build Armour 0 documented as a calculated result, and skills rendered via the selected-gem panel instead of inline pills.
- **Passive tree performance:** the mid-zoom stall was root-caused (EdgeCache re-rendering every tile when zoom crossed a 10% bucket) and fixed with zoom-independent tiles, incremental builds and a seam gutter, plus a new edge-render test. Mid-zoom draw callback 31.6 → ~11 ms at 735×695 review size. **Not yet closed:** a clean @1080p + idle-system + Deck-class re-measure against the 16.7 ms p95 gate (frame-cadence reads were environmentally noisy during the session).
- **Route planner (backend + UI, wired 2026-12-16 afternoon):** `crates/passives` gained `Route`, `RouteGraph::shortest_route` / `route_options` / `apply_route`; 14/14 tests green, including a real 6-hop route on the live 4.9k-node Witch tree. `passive_view.rs` wiring landed: a "Find routes" button + options panel (cost · node-chain labels, whole-route apply under budget validation), Undo/Redo buttons + Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z history, point-free planning marks (button + shift-click), and the HTML campaign-reward marker ring (14 slots from `campaign.js` `drawMarkers`, desaturated "unmatched" state) drawn around the Infernalist portrait on both tree draw paths. Verified by the new ignored display test `native_passive_undo_routes_and_marks_wiring` (passes on a real GTK display) and a live window capture showing the marker ring.
- Still open after this addendum: runtime QA of the Minions / gear_diff / passive_route pages on a stable build, general editable builds beyond the pinned plan, and the six long-term parity gates in the coordination record (`REMAINING_NATIVE_PARITY_2026-12-16.md`).
