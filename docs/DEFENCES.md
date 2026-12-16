# Native Armour and Evasion ratings

The planned Witch/Infernalist fixture uses native typed flat and increased
modifiers separately: local base + local flat, then local increases and the
separate armour quality multiplier, rounded nearest at the **item** stage.
Sum the resulting item ratings with global flat and base 7 Evasion, optionally
apply one observed full Armour/Evasion conversion on the base, then apply the
destination's global increased/reduced layer and round nearest at the
**character** stage. The conversion does not carry source-only increases.
These numbers are ratings, not evasion chance, physical reduction, Armour
applying to elemental damage, or Runic Ward.

The rule is pinned to [PoB2 v0.26.0 Misc.lua base values](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Data/Misc.lua#L285-L292),
[local item rating/rounding](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Classes/Item.lua#L2668-L2704),
[conversion/final rounding](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Modules/CalcDefence.lua#L1339-L1417),
and [full conversion mod wording](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Modules/ModParser.lua#L2420-L2488).
Complex conversions, conditional ratings, unknown native bases, and ambiguous
captured Armour/Evasion ranges are rejected instead of shown as complete totals.
The planned canonical model can evaluate typed native ranges, and unsupported
socket effects are explicit.

A fresh independent offline Chromium pass of the original planner gave:

| Fixture | HTML Armour / Evasion | Native Armour / Evasion |
|---|---:|---:|
| Planned | 0 / 7 | 0 / 7 |
| Recorded Set I | 577 / 262 | 578 / 263 |
| Historical Set II | 455 / 108 | 455 / 109 |

For historical Set II, the item headers are 439 + 16 Armour. Evasion is
(7 base + 13 gloves + 18 ring + 51 ring) × 1.22 = 108.58. The original HTML
used a floor; the native result follows nearest rounding and matches the
owner's historical in-game L56 screenshot (455 Armour, 109 Evasion).
For recorded Set I, the math is 455 × 1.27 = 577.85 and
(7 + 13 + 187) × 1.27 = 262.89. This is a known subtotal, not a live Set I
verification: the right ring is art-only. The captures use explicit
tooltips and no inferred live tree/conversion; local stats, already included
in exact header values, are never reapplied. Captured 78 Ward is only 66 + 12
visible item header values. An ambiguous Ward header suppresses its subtotal
without invalidating Armour or Evasion.

Test: `cargo test --offline -p calc --lib defences`.
