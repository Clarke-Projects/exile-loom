# Native standard crafting: added and replaced modifiers

`crafting::workbench` now exposes four additional deterministic branches.
The existing Regal/Exalted API is unchanged.

| Standard currency | Checked input | Selected branch |
|---|---|---|
| Transmutation | Ordinary Normal, zero explicits | One eligible prefix **or** suffix; upgrades to Magic. |
| Augmentation | Ordinary Magic with free 1-prefix / 1-suffix capacity | One eligible affix, retains existing modifiers and Magic rarity. |
| Annulment | Ordinary Magic or Rare, at least one verified explicit | Removes one explicitly selected recorded affix; rarity and all other rolls retained. |
| Chaos | Ordinary Rare, at least one verified explicit | Removes one explicitly selected recorded affix, adds one legal ordinary affix, preserves rarity/count and all untouched rolls. A full Rare is allowed because removal happens first. |

`preview_extended(pool,item,op,None)` returns removals for Annulment/Chaos,
or add candidates for Transmutation/Augmentation. To inspect Chaos replacement
after selecting an existing explicit, pass its stable ID as `Some(removed)` on
the same input item. The replacement pool is recalculated from the remaining
native prefix/suffix capacity, item level, tags and native groups. Removed-family
and overlapping-group repeats are reported in `withheld_repeat_candidates`,
not guaranteed possible or impossible: the pin does not resolve immediate
rerolls. Candidate order is not probability.

`choose_extended` validates the requested removal and optional addition again
and returns a new before/after scratch state. It never mutates the selected
item, consumes currency, invokes the game, samples RNG or estimates odds.
Existing numeric rolls must be checked native records; added bounds use
verified native stat order. Unverified joint numeric tuples remain
non-selectable. Corrupted, mirrored, special, locked/fractured or unknown state
must fail closed; an active Omen or enhanced currency variant is not the
standard operation described here.

Vaal, Chance and Architect remain inspect-only. Exact native currency item
records are `CurrencyCorrupt`, `CurrencyUpgradeRandomly`, and
`CurrencyIncursionDoubleCorrupt` under `Metadata/Items/Currency/` in the
verified 1.0.0.4 native seed. Chance explicitly names destruction and requires
Normal rarity; Architect explicitly names destruction and requires corrupted
equipment or a jewel. Ordinary Vaal/Chance previews reject corrupted targets;
mirrored and special/unverified states are withheld. No exact Chance unique
acquisition source restrictions, Architect outcome-routing table, or
server outcome weights are available. No branch is applied.

**Vaal source records:** the verified seed's `special-mods.sqlite` stores 126
`Corrupted` category rows (108 in `item` domain); the inspector shows only
`generation=corrupted` item-domain rows with an ordered positive **non-default**
base-tag match and sufficient explicit item level. This deliberately excludes
e.g. Jewel defaults and monster/Sanctum records. Bone Wand:
`mod:CorruptionIncreasedCastSpeed1`, tag `wand`, ilvl 1, native
`base_cast_speed_+%` bounds 10–15. These are matching source records, **not**
a verified Vaal outcome pool, probability distribution, or proof of eligibility.
The raw numbers on native tag rows are never interpreted as server odds.
Ordinary equipment only; Unique variant restrictions and jewel outcomes are
not represented. Same-appearance, implicit replacement, socket/quality,
Omen/alternate source and other branch rules still need source evidence. No
socket, modifier, roll, destruction or recipe result is synthesized.

Sources are the boot-verified underlying game records in the pinned native
`base-items.sqlite` and the existing per-base prefix/suffix pools. Exact native
currency IDs and localized descriptions/directions are returned as
provenance. See the [official 1.0 patch notes](https://pathofexile2.com/community/post/683/comment/1569)
for patch-level context and the [extracted in-game currency text](https://poe2db.tw/us/Rarity)
for inspection; no static guide's odds enter this implementation.

Verify: `cargo test --offline -p crafting`, including a real Bone Wand pool
519 chain at ilvl 80, tier 8 excluded at 79, full Rare Chaos, replacement-repeat
boundary, no silent over-cap/double-group actions, and corruption/mirror/special
locks. GTK integration is separate.

### Singleton active Annulment Omen recipe

For ordinary unlocked Magic or Rare equipment only, the inspected source may
force one removal when one and only one explicit on the selected side is
eligible. The 1.0.0.4 native `base-items.sqlite` descriptions for
`Metadata/Items/Currency/OmenOnAnnulRemovePrefixes` (Sinistral),
`Metadata/Items/Currency/OmenOnAnnulRemoveSuffixes` (Dextral) and
`Metadata/Items/Currency/CurrencyRemoveMod` (standard Orb of Annulment) are
verified at load. The caller must explicitly assert that the named Omen
is the sole active crafting Omen for that step. This is not a reading of
actual inventory, and it is not a probability that the player can apply it.

Portable recipe schema 2 records `activeOmen` alongside the exact Annulment
currency ID and before/after affix identity and rolls. Existing schema 1
recipes are unchanged. Validated replay produces one Omen plus one Annulment
of simulated spend for each successful singleton step. A blocked or invalid
whole replay produces no result, no spend receipt, and no mutations. Zero
or multiple eligible on the side, special or unknown modifiers, or a stale
source remain blocked. No selection probabilities or range distributions
are inferred. This change adds the core/import path, not a new Workbench
control to author an Omen step.
