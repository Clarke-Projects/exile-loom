# Native passive-tree viewer

The GTK passive tab uses the verified graph database. Open any unarchived saved build, including Demon Magus, then select **Passive Tree → Passive graph**. Plan up to **123 main** points and **8 separate Ascendancy** points. A lower main planning limit is optional; the displayed caps are not a claim that the character has earned those points. Allocated points at an old limit are preserved, not silently refunded.

On the canvas, click an eligible adjacent node to allocate. Click an allocated, disconnected or unaffordable node to inspect it. Use **Refund passive** in the inspector to refund without disconnecting the remaining route. **Shift-click** marks without spending. Use **Find routes** and select a row to fit and preview that route in dashed gold. This spends nothing until **Apply selected route**. The inspector scrolls independently so route text and search results cannot resize or displace the canvas.

Edits are saved to the same build and feed its calculated views. Published guide evidence, original snapshots, in-game captures, and other builds stay untouched. An incomplete imported tree can start a local route on the same saved build without replacing its source evidence. Weapon-set allocations remain in **Weapon routes**. Archive or temporary read-only views cannot write.

- Scroll to zoom around the pointer; drag to pan. Click the minimap to reposition, and use its cyan outline to see the viewport. Tab to **Passive tree map** (or click the map) for the HTML navigation keys: arrows pan 66 logical pixels; **+**/**=** and **−** zoom around the center; **/** focuses passive search. These keys move only the view, and do not capture text typed in the search field.
- **Whole tree**, **Main tree** and **Allocated only** filter the graph without mutating the plan. **Fit allocation** is unavailable for an empty plan. **Class start** jumps to the graph's actual class root.
- **Center hub** fits the in-game frame and portrait. Click a reward socket on its rim, or use **Reward sockets** in the inspector. The 16 fixed socket bindings in the packaged evidence show their reward options on hover or click. They start unrecorded; a screenshot highlight is not a saved choice. **Save reward choice** records the selection in the local build’s checklist without spending passive points. The built-in plan can have a separate local checklist; expected source data and in-game claims remain unchanged. Imported references and archived builds are read-only. Scoped effects that are not integrated remain explicitly identified.
- Search by name, stat text or game ID. Enter opens the best match; activate a result to inspect it. The inspector reports the exact game ID, allocation state, ascendancy ID if applicable, and pinned passive lines.
- At closer zoom levels, the canvas uses the original active/inactive icon atlas and matching frames. The inspector also uses the exact atlas rectangle. Missing art uses a neutral graph marker rather than borrowed artwork.

## Point panel

The right rail uses game-inspired brass plaques for Skill Points, red Weapon Set I, green Weapon Set II, and Ascendancy Points. The large value is the remaining planning allowance; the smaller figure is spent/cap. Use **Plan cap → Set cap** (or Enter) to apply an ordinary planning limit. Search is directly beneath the plaques. **Ctrl+F**, **Ctrl+Shift+B** and **Ctrl+Shift+R** focus search, focus the editable cap and preview routes, respectively, when the tree has focus.

A weapon-set row shows remaining points only for an explicitly recorded, validated scoped route. With no scoped route it shows a dash instead of a fabricated allowance. The main figure in a scoped projection counts shared plus the active set; it does not add either weapon-set cap to the main pool. None of the counters represents campaign points earned in the game.

## Source and limits

The graph comes from the pinned GGG export already regenerated into the native release database. The WebP sheets and atlas manifest in `assets/passive-tree/` are copied byte-for-byte from the sibling offline planner's pinned sprite pack. The app does not fetch replacements online. It uses pinned node positions and links, with curved orbit arcs where present. The Witch family draws the original game-derived rim and the selected portrait; see [art provenance](../assets/passive-tree/HUB_ART.md). Weapon routes and ordinary verified Sapphire assignments are scoped as described below. The inspector follows base exported stat text; it does not calculate the selected skill or invent unspecified modifiers.

## Validation

```sh
cargo test --offline --workspace
GSK_RENDERER=cairo cargo test --offline -p desktop native_passive_widgets -- --ignored
```

The opt-in test needs a local display, builds the actual GTK tree, selects Wildsurge through the inspector, checks its pinned icon crop, toggles allocated filtering, activates fit controls, and verifies a blank Warrior stays unallocated with an available class-start action.

Run the packaged pointer regression on an isolated X11 window with `tools/passive_canvas_qa.sh <output-directory> <packaged-launcher>` (requires Xvfb, Openbox, xdotool, ImageMagick and sqlite3). Set `EXILE_RUN_CANVAS_QA=1` to run it against the staged package before updating the launcher. No existing build is touched.

## Current scoped builds

New native builds can save a common route;
the **Weapon routes** tab explicitly adds Set I/II paths inside the recorded
budget. The active set from Equipment also updates the rendered route and
character subtotals. Generic attribute choices on a scoped route are explicit,
not inferred from a search glow. Jewel assignment currently covers verified
Sapphire rolls in eligible shared ordinary sockets only.

All drawing uses the pinned official graph and original covered sprites. The
caches preserve exact sprite pixels and avoid decoding the full atlas each frame.
Other class/ascendancy portraits, special jewel mechanics, every passive stat,
and full ornament/orbit styles are not implied by the graph view.


## EL-06 control and evidence scope (14e89f9 baseline)

| Workflow | Current native scope |
|---|---|
| Class/ascendancy navigation and inspector | Class start uses the checked graph; search opens exact IDs; pinned ascendancy choices store one explicit selected effect and do not guess a new root. Special jewel mechanics and an absent unique Abyssal Lich graph start remain unverified. |
| Route editing, preview, reset, undo/redo, export/import | Existing native controls and fixtures. Keyboard camera navigation does not call the route save handler or change allocation. |
| Tree Diff | Read-only explicit same-class route comparison; not an HTML overlay. |
| Hub markers and campaign | Sixteen verified marker/reward links and exclusive options where applicable; viewing never marks a claim. This change adds no marker match, campaign points, artwork or source-data edits. |
| Rendering and performance | Existing viewport clipping and portrait-cache receipts remain relevant. The change reuses the camera/redraw path and adds no rendering work per frame. The stricter whole-app 1080p/Deck 16.7 ms p95 acceptance test is separate, not certified by the keyboard replay. |
