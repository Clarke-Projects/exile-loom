# Curse evidence and a single explicit target scenario

T9 displays the base curse lines for the exact gem ID, action ID, stat set
and rank. The source selector is the pinned **RePoE 1.0.0.4** skill-gems SQLite,
not the mutable upstream URL. The projection records its exact database hash
and individual row hashes. Regenerate with `tools/export_curse_preview.py
data/poe2-1.0.0.4-native-seed-v1/skill-gems.sqlite crates/calc/src/curse-ranks.json`.
The native catalog test compares all 400 action/rank rows to the pinned
source (10 `AppliesCurse` actions × 40 ranks).

- Catalog effects include curse delay, radius, duration and rank-specific
  enemy level limits where provided. Enfeeble damage, Temporal Chains slow
  and expiry, Dominate minion mechanics, Repulsion Fragility, and the tier-0
  non-cuttable elemental curses are evidence only.
- An optional target scenario uses only one relevant, cuttable curse:
  Elemental Weakness, Despair, or Vulnerability. Choose an exact rank
  manually, plus the enemy level if that rank specifies a limit.
  Elemental Weakness and Despair subtract the base reduction only from
  applicable entered resistance. Unknown values stay unknown without clamping.
- Vulnerability uses exact pre-curse Total Armour and requires confirmation
  that Armour Break, Armour Ignore, or other Armour-altering effects are not
  present. It subtracts the flat amount, floors at zero, and feeds the result
  into the existing physical mitigation calculation for that hit only. It
  does not set Armour Break or any associated damage-taken state. A cold-only
  hit is unaffected and does not request Armour, including alongside a
  separate Physical hit in the same display.
- These scenarios assume one explicitly active, base-rank curse for one
  pre-critical hit. They do not model quality, skill supports, character
  curse effect, boss curse resistance, automatic activation, duration,
  stacking, other Armour bypass mechanics, or sustained DPS. No base hit,
  fixed snapshot, save or MCP interface changes.

## Pinned Vulnerability rule

[PoB2 v0.26.0 action stat map](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Data/Skills/act_int.lua#L23418-L23445)
interprets the game stat `base_skill_buff_total_armour_-_to_grant` as enemy
`IgnoreArmour` (BASE), not Armour Break or a negative Armour debuff.
The [rank rows](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Data/Skills/act_int.lua#L23452-L23491)
match the pinned catalog (e.g. rank 10: 1,136 and target level up to 52;
rank 20: 19,210 with no listed cap; rank 40: 57,100).
[PoB2's Physical mitigation order](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Modules/CalcOffence.lua#L4310-L4335)
first resolves Armour, then applies IgnoreArmour to positive Armour with a
zero floor, then computes Physical mitigation. This verifies the standalone
case, not overlaps. The [GGG 1.0.0c patch](https://pathofexile2.com/en/community/post/12865)
changed the monster curse, not these pinned player ranks.

Numerical regression (entered values, not a boss preset): 100 Physical + 100
Cold, 20,210 Armour, 25% Cold resistance. Uncursed: 25 + 75 = 100.
Vulnerability rank 20 leaves 1,000 Armour: 50 + 75 = 125. With only 5,000
initial Armour, the curse floors Armour at zero: 100 + 75 = 175.
