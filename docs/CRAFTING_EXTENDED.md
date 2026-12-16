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

`hazard_evidence` reports pinned Vaal, Chance and Architect descriptions only:
Vaal corrupts an eligible target, while Chance and Architect explicitly name
possible destruction. Neither class-specific outcome pools nor odds nor an
apply/destruction transition are claimed. No socket values are synthesized.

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
