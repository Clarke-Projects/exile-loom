# Explicit target hit preview

This uses the typed pre-critical hit already shown by the skill system. Enter
target Armour and the **effective** resistance of each relevant type.
A blank entry does not mean zero. The preview only appears for a verified
typed hit, and missing defences or incomplete breakdowns have no result.

The preview does not rewrite gem-card totals, estimate chance to hit or
critical damage, infer a monster or game state, apply penetration/Exposure/
armour break, or calculate DPS. It does not include unrelated or alternate
components. Changes are temporary and not saved to builds.

For Physical damage use the Armour curve on each endpoint independently.
This gives endpoint bounds; it is not PoB's average-hit estimate.
For non-Physical damage use the entered effective resistance. Input bounds
are user-interface validation, not assertions about game stat caps.

Pinned PoB2 v0.26.0 source:
- [Armour calculation, CalcDefence](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Modules/CalcDefence.lua#L53-L66)
- [Armour ratio, Data](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Modules/Data.lua#L245-L260)
- [Monster Physical reduction cap, Misc](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Data/Misc.lua#L380-L392)
- [Effective resistance multiplier, CalcOffence](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Modules/CalcOffence.lua#L4400-L4406)

The native preview can separately apply one explicitly active base-rank
curse to entered pre-curse defences (see [Curse evidence and
scenarios](CURSE_PREVIEW.md)). The separate MCP target object on
planned_calculations(skill_damage) only takes effective defences and returns
a targetPreview per part; it has no curse controls.
