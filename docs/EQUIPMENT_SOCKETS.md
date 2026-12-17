# Native Equipment sockets

The Equipment tab has three views:

- **My worksheet:** Start with the socket-capable bases from the Demon Magus target. No number, socket contents, or newly planned effects are assumed. Declare socket count and choose *Contents not recorded*, *Leave socket empty*, or a compatible supported augment for each. The native item category determines tooltip effects. Filled entries must be cleared before shrinking the declared count. Socket labels and augment artwork use the native app; there is no embedded browser.
- **Published example:** Read-only Ghazzy/Lollash Endgame augment rows, in the order captured by the local published export. The source lists filled augments only; it does not establish how many sockets are empty. In particular, two Desert runes in Pain Shell display twice, not as one deduplicated entry.

- **In-game capture:** the owned Bones of Ullr has one visible occupied marker. Neither its contents nor the total socket count are asserted. The separate published boots augment is not applied.

The worksheet is independent of the web planner, captures, loadout edits and any future calculator. Its local file is `$XDG_CONFIG_HOME/demon-magus/equipment-sockets-v1.json` (defaults to `~/.config`). Each slot maps to an array of `{ "state": "unknown" }`, `{ "state": "empty" }` or `{ "state": "filled", "id": "<full native catalog ID>" }`. An omitted slot has no worksheet declaration; an explicitly empty array declares zero sockets. Save is atomic and an unreadable or incompatible existing sheet is left untouched.

## Verified inputs and limits

- Item names and categories match `../My build/Demon-Magus-equipment-planned.json` and the native catalog. Upper worksheet limits are the per-base `socketLimit` from the pinned PoB2 base module in `../My build/gear-editor/pob-gear-sources.tar.gz`: Bone Wand, Clasped Sceptre, Ancestral Tiara, Sirenscale Gloves and Lattice Sandals = 3; Sacramental Robe = 4. These include optional/special sockets and are **not** predictions of natural socket counts or a simulator of how to obtain each socket.
- The example is sourced from `../Infernalist/Published planner exports/Infernalist - Endgame.build` and its checked local normalized `ghazzy-gear.json` (raw Endgame equipment `rs` arrays); the original exports are not modified.
- Exact augment names, scope, ordinary effect lines and the supported listed per-augment limit come from the pinned native `augments.sqlite`, seeded from the existing RePoE catalog. The current native worksheet offers a small pinned set with complete art and known effect mapping. Per-item modifiers, corruption/Superior/unique socket exceptions, Ancient and Bonded mechanics are not simulated.
- Augment and equipment artwork are the byte-identical subsets staged from `../My build/assets/poe2-codex/` and `../My build/assets/poe2-gear/`, originally GGG game artwork from the pinned catalog's art bindings. No remote lookup is needed at runtime.

## Test

```sh
cargo xtask build-data
cargo test --offline --workspace
cargo run --offline -p desktop -- --smoke
```

The test checks the distinct native wand/armour effects, invalid placements, the supported one-copy limit, worksheet ceilings, and atomic round-trip of unknown/empty/filled states. The GTK smoke test presents a real window and cycles through the Equipment page without changing the worksheet.

## Current socket rendering and calculations

**Equipment** shows socket markers on the item tiles as well as detailed artwork,
exact augment identity and slot-specific effects. The **Progression** tab shows
the active planned sockets, separate from archived stages. An occupied marker
with unrecorded contents stays distinct from a recorded empty socket and from
no evidence at all; the owned corrupted Bones of Ullr retains its recorded
unknown contents. An un-applied worksheet isn't shown as a socketed result.
Approved ordinary runes can be explicitly applied to a copied plan with two explicitly confirmed ordinary sockets on the reviewed Sacramental Robe and one on other reviewed items; no special or unverified effects
are added. Exported build backups retain the validated worksheet and placements.

## Editable native builds

In **Equipment**, select an equipped ordinary item and choose **Edit item
sockets**. Record its count (including an explicit zero) and choose a pinned
compatible augment, an empty socket, or an occupied socket with unknown
contents. This records a plan; it does not simulate adding sockets, infer
count from rarity, or imply changes in PoE. Unique/special/corrupted and
socket-bonded rules are not inferred. The picker uses the same reviewed
augment catalog and ordinary effect text as the worksheet.

The record is bound to the exact equipped base and saved with the build:
weapons are independent per set, and body/helmet/gloves/boots are shared.
Updating exact rolls on the same base keeps the record; replacing the base
drops the old slot record. Native backups preserve these records and validate
them against the equipped item and catalog on import. Equipment displays the
augment icon and checked effect text. The draft character sheet applies the
checked Fire/Cold Resistance rune effects only when the recorded character
level meets their pinned requirement. Other effects are identified as not
counted rather than added to partial totals.
