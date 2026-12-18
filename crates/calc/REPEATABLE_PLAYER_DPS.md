# Player hit DPS subtotal

Only source-reviewed repeatable actions get this subtotal, never from a generic
catalog cast-time field alone. The shared skill-group calculation derives it
from the current active-set hit projection and verified speed inputs. Entangle's
separately verified tooltip calculation is unchanged. No target, encounter,
accuracy, duration, trigger or overlapping hits are inferred.

- RePoE 1.0.0.4 CometPlayer normal stat set (2.4 s, crit 13%) and
  EssenceDrainPlayer Projectile (0.8 s, crit 7%); exact normal component is
  selected, not infused Comet, Decay or the damage-over-time component. The
  number is a scoped hit subtotal; known unconditional modifiers from the
  shared spell evaluator apply, not unmodeled Area and conditional modifiers.
- PoB2 v0.26.0 ArmourBreakerPlayer, GaleStrikePlayer (Wind Blast),
  StormWavePlayer: ranked attack speed uses the neutral rate, −25%, and
  −25% respectively; Armour Breaker adds 0.15 s before the rank multiplier.
  PoB [CalcOffence L2912–2955](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Modules/CalcOffence.lua#L2912-L2955)
  and [Item L2608–2615](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Classes/Item.lua#L2608-L2615)
  explain order and local APS rounding. Use the catalog weapon's base attack
  time, never its displayed skill castMs. This initial result is the
  noncritical landed hit subtotal, not crit- or accuracy-weighted attack DPS.
- Sources: pinned PoB2 skill tables pob/src/Data/Skills/{act_str,act_int}.lua
  and exact release action/stat sets in the installed catalog. Numeric verified
  links only; unreviewed support or weapon rate means no rate result, not zero.

The checked subtotal is carried separately from component hit/DoT values
through the planned snapshot and draft reports. Gear Diff keys it by exact
action and skill ID on both sides, changes only the selected source slot, and
does not add it to another metric. The MCP response schema is unchanged.
