# Mana regeneration and maximum Life

The pinned GGG passive tree identifies Soulless Form as #33570. Its exact
Mana lines are independent: no inherent Mana regeneration disables the base
maximum-Mana term; regenerate Mana equal to 6% of maximum Life per second
adds a base term. At 1,770 maximum Life, that contribution is exactly
106.2 Mana/s before modifiers. This is regeneration, not maximum Mana,
a flask/Remnant gain, or observed Comet uptime.

PoB2 v0.26.0 [ModParser.lua, lines 3234–3237](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Modules/ModParser.lua#L3234-L3237)
sets the inherent toggle independently and models the cross-resource term
as a BASE percentage of the referenced stat. [CalcSetup.lua, line 914](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Modules/CalcSetup.lua#L914)
applies the toggle only to inherent Mana regeneration.
[CalcDefence.lua, lines 1616–1633](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Modules/CalcDefence.lua#L1616-L1633)
sums increased/reduced regeneration and recovery rate together; the
“No Mana regeneration” flag suppresses the complete result. Existing
flask recovery logic is separate and unchanged.

The native calculation reads exact unconditional maximum-Life Mana
regeneration lines from validated allocated passives. Missing Life or
an unassigned attribute which could become Strength makes the dependent
subtotal unavailable, unless a known no-regeneration effect already proves
zero. Both shared draft and compatible legacy snapshot formats consume
the same base rule. The legacy reference remains restricted to its
reviewed schema, and captured observed character-sheet readings are not
overwritten or extrapolated.
