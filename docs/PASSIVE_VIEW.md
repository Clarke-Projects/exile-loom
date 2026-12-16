# Native passive-tree viewer

The GTK passive tab reads the same verified tree graph database as the native Codex. The bundled Demon Magus plan and imported references are read-only. To allocate your own route, use **Builds → New build**, open **Passive Tree**, enter a budget and select **Set point budget**. Blank builds start at the actual class root.

On the editable **Passive graph**, click an adjacent passive to spend a point. The allocated node and its connections update immediately. Clicking an already allocated, disconnected or unaffordable node only inspects it. **Refund passive** in the inspector is deliberate and cannot disconnect the remaining route. **Shift-click** marks a node without spending, even after using search. **Undo**, **Redo** and **Find routes** operate on an editable route. Search by an exact ID with a leading `#`, or by the name/stat.

- Scroll to zoom around the pointer; drag to pan. Click the minimap to reposition, and use its cyan outline to see the viewport.
- **Whole tree**, **Main tree** and **Allocated only** filter the graph without mutating the plan. **Fit allocation** is unavailable for an empty plan. **Class start** jumps to the graph's actual class root.
- Search by name, stat text or game ID. Enter opens the best match; activate a result to inspect it. The inspector reports the exact game ID, allocation state, ascendancy ID if applicable, and pinned passive lines.
- At closer zoom levels, the canvas uses the original active/inactive icon atlas and matching frames. The inspector also uses the exact atlas rectangle. Missing art uses a neutral graph marker rather than borrowed artwork.

## Source and limits

The graph comes from the pinned GGG export already regenerated into the native release database. The WebP sheets and atlas manifest in `assets/passive-tree/` are copied byte-for-byte from the sibling offline planner's pinned sprite pack. The app does not fetch replacements online. It uses official node positions and links, with straight line edges. Themed ascendancy panels and curved orbit rendering are still open. Weapon routes and ordinary verified Sapphire assignments are scoped as described below. The inspector follows base exported stat text; it does not calculate the selected skill or invent unspecified modifiers.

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
