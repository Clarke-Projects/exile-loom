# Native passive-tree viewer

The GTK passive tab uses the verified graph database. Open any unarchived saved build, including Demon Magus, then select **Passive Tree → Passive graph**. Plan up to **123 main** points and **8 separate Ascendancy** points. A lower main planning limit is optional; the displayed caps are not a claim that the character has earned those points. Allocated points at an old limit are preserved, not silently refunded.

On the canvas, click an eligible adjacent node to allocate. Click an allocated, disconnected or unaffordable node to inspect it. Use **Refund passive** in the inspector to refund without disconnecting the remaining route. **Shift-click** marks without spending. Use **Find routes** and select a row to fit and preview that route in dashed gold. This spends nothing until **Apply selected route**. The inspector scrolls independently so route text and search results cannot resize or displace the canvas.

Edits are saved to the same build and feed its calculated views. Published guide evidence, original snapshots, in-game captures, and other builds stay untouched. An incomplete imported tree can start a local route on the same saved build without replacing its source evidence. Weapon-set allocations remain in **Weapon routes**. Archive or temporary read-only views cannot write.

- Scroll to zoom around the pointer; drag to pan. Click the minimap to reposition, and use its cyan outline to see the viewport.
- **Whole tree**, **Main tree** and **Allocated only** filter the graph without mutating the plan. **Fit allocation** is unavailable for an empty plan. **Class start** jumps to the graph's actual class root.
- **Center hub** fits the in-game frame and portrait. Click a reward socket on its rim, or use **Reward sockets** in the inspector. Thirteen screenshot-verified sockets show the game’s reward and every option on hover or click. They start unrecorded; a screenshot highlight is not a saved choice. On a local character build, use **Save reward choice** to change the checklist explicitly, or manually match a remaining unknown socket to the name shown by the game. Viewing or matching never records a claim or spends points. Scoped, display-only effects are still identified as unmodeled. The bundled build shows the ring but does not record character claims.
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
