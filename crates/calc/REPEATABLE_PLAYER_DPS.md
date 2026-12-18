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

## Ordinary uninfused hit components

The same evaluator accepts these explicit **uninfused baseline** contracts
from RePoE, native catalogue, and independently reviewed PoB2 act_int.lua:

| Skill | Exactly one modeled hit | Base cast | Rank-20 base roll / crit |
|---|---|---:|---|
| Arc | Initial selected target, excluding chains | 1.10 s | 31–585 Lightning / 9% |
| Ice Nova | Self-centred normal nova, never a Frostbolt-origin cast | 1.00 s | 131–196 Cold / 12% |
| Fireball | Normal primary projectile component, no explosion or firebolts added | 1.20 s | 266–399 Fire / 7% |

These are before mitigation, no alternate origin or radius/overlap inference.
No automatic infusion state or encounter uptime is inferred. The shared
scope is visible in the card/inspector and stays separate in Gear Diff.
The mandatory source replay verifies the exact normal stat set, alternatives,
timing, crit and every one of the 120 rank rows, not display-name matches.
