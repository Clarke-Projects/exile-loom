# Native equipment comparison

The read-only Gear Diff compares the bundled Set I item capture to the selected build's equipment. The source's explicit current-slot records override legacy base slots, even if a newer record contains fewer known fields. In particular, the current right ring is an Amethyst Ring with unverified rolls; the older Glyph Knuckle rolls do not carry over. The remaining captures may predate the current Set I confirmation.

A selected slot shows exact recorded properties, item evidence, socket state and modifier text. Numeric deltas require the same single-roll wording and unit on both sides. Duplicate wording, ranges and unmatched modifiers stay visible as source text without inferred deltas. Percent roll differences are percentage points. The sceptre capture reports post-local displayed Spirit; the planned fixture reports base Spirit, so these labels are explicitly different. An absent value is never substituted with zero.

The capture is deliberately not a full native calculator input. The comparison does not imply a DPS or total Spirit change for an item swap. No file or build is modified by changing the selected slot.

Regenerate the minimal bundled item capture with:

```sh
python3 tools/export_equipment_comparison.py
```

The generated JSON records the SHA-256 of the legacy source. It contains no screenshots or full character sheet.

Verify with:

```sh
cargo test --offline -p desktop gear_diff
cargo test --offline -p desktop gear_diff::tests::native_diff_swaps_rendered_slot -- --ignored
```
