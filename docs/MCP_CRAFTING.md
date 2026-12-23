# Native crafting over MCP

The local MCP server advertises six additional read-only tools when started
with a verified release catalog. They use the same Rust crafting workbench,
portable item and checked recipe engine as GTK. No game, inventory, file,
or saved-build changes occur. A result item is a portable ordinary scratch
document, not an equipped item. It can be opened in the native workbench or
submitted through a separately owner-reviewed equipment proposal.

## Agent workflow

1. Use `catalog_lookup` (bases) to obtain the exact base metadata ID. Call
   `craft_base_pool` with that ID and an explicit item level (1–100).
   It returns an unmodified Normal portable item and a page of positively
   eligible, item-level-matched prefix/suffix records. Optional `side`,
   `query` (literal substring of display text or ID), `offset` and `limit`
   select relevant rows. Keep the returned item document for subsequent calls.
   Alternatively use `craft_prepare_item` with exact selected affix IDs and
   rolls to validate a Normal/Magic/Rare planning item directly. The
   portable item is returned without a currency recipe or outcome claim.
2. Call `craft_preview` with the document as `item` and an operation:
   `transmutation`, `augmentation`, `regal`, `exalted`, `annulment`,
   or `chaos`. Chaos initially returns removable affixes; call again with
   an exact `remove_id` to see the replacement pool. Request `section`
   additions/excluded/withheld, and paginate the selected rows. Counts for
   each section are unfiltered; the page reports its filtered total.
   The native engine excludes incompatible families/groups, full sides,
   insufficient item levels, and uncertain eligibility. Rows with unverified
   multi-variable roll coupling are visible but not selectable.
3. Call `craft_choose` with the same item, operation, and its exact choices.
   Additions use `add: {"id":"mod:…","rolls":[…]}` in native stat order,
   not tooltip numbers. Annulment requires `remove_id`; Chaos needs both
   removal and addition. Alternatively choose Annulment plus
   `active_omen:"sinistral_annulment"` or `"dextral_annulment"` with no
   explicit removal/addition, only if exactly one modifier is on that side.
   The output is a checked item and recipe, not a random outcome. To extend
   a recipe, pass its output item as the next input and its recipe as
   `previous_recipe`. The previous recipe must replay exactly to that item.
4. Call `craft_replay` with the returned recipe to independently check
   the complete sequence, final item, and currency counts. A changed roll,
   result or rule ID fails the complete replay. Recipes are bounded to 32
   steps; the transport's frame and reply limits still apply. The verified
   roll rows expose exact stat IDs and native values.

For example, a Bone Wand can be initialized with:
```json
{"base_id":"Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2","item_level":84,"side":"suffix","query":"Cast Speed"}
```

Then use the returned portable item in a Transmutation preview and explicitly
choose a verified cast-speed modifier. Never interpret positive native tag
weights as probability: these tools report `verified_server_odds:false`.
The ordinary planning pool covers more base categories than the reviewed
native currency scenarios; the context marks whether a currency scenario is
supported. No currency simulation is offered outside that native scope.

## Destructive currencies

`craft_hazard` accepts a validated ordinary item, `hazard` (vaal, chance,
architect), and explicit booleans corrupted, mirrored, special_or_unknown_state.
They are scenario assumptions, not verified in-game inventory facts. The
native engine returns known blocks, unverified rules, or pinned eligible-level
corruption *reference rows*, not confirmed currency rolls. The same shared
conditional consequence families are shown in the native workbench.

`conditional_outcomes` describes only the effects explicitly named in the
pinned native currency help. It is not a complete target-specific probability
table. The optional `active_omen` is `none` or `chance_protection`; the latter
requires the exact pinned Omen of Chance record and excludes destruction. The
optional `select_outcome: "destroyed"` requires `active_omen: "none"`, an
appropriate currency and no known target restriction. It returns an exact
*terminal consequence conditional on server acceptance and selection*, not a
server result: `selected_preview.item_survives=false`, `item=null`, no recipe,
no sampled result, no mutation. Chance-specific target eligibility and the
other surviving item transformations remain unknown. No outcome probabilities,
currency spend or target acceptance are inferred. Unique and special items
are outside the ordinary portable item format.

No endpoint accepts arbitrary paths or writes a recipe file. Export/import
and saved-build persistence use their owner-controlled native workflows.
