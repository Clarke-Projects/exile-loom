# Ordinary weapon-granted actions

The app's native data knows the four gear-granted action IDs, but unlike
cuttable skills their native detail has no exact-level projection row.
Treating the stored gem level or generic 1000 ms `castMs` as either natural
rank or APS would therefore be wrong.

| Exact active main-hand category | Action | Allowed offhand for this ordinary case |
| --- | --- | --- |
| Bows | `MeleeBowPlayer` | Confirmed empty or Quiver |
| One Hand Maces | `Melee1HMacePlayer` | Confirmed empty |
| Two Hand Maces | `Melee2HMacePlayer` | Confirmed empty |
| Quarterstaves | `MeleeQuarterstaffPlayer` | Confirmed empty |

The file `default-weapon-data.json` pins each exact RePoE/PoB skill action,
native gem ID and matched pair rule. Raw weapon class `Warstaff` maps to the
native Quarterstaves category. Class fallback is documented in generated
[CharacterMeleeSkills.lua](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Data/CharacterMeleeSkills.lua)
and applied by
[ItemTools.lua](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Modules/ItemTools.lua).
An individual item can replace or disable a displayed skill. Do not mount
this as a real derived grant until the active set and any replacement
implicit have been checked. No inactive set, legacy unknown offhand,
pair attack, crossbow reload, dagger Ambush or sword coating is inferred.

The [natural rank lookup and selected-set dispatch](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Modules/CalcSetup.lua)
use the highest rank requirement no higher than character level, capped by
the matching underlying [gem's natural cap](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Data/Gems.lua).
The PoB natural cap is rank 20; the RePoE/PoB hit curves agree across those ranks. Character
35 is rank 9, 36 is rank 10 / 191%, 90+ is rank 20 / 312%; unsupported
characters are not assigned a default. Levels above the natural cap can be
present in RAW files, but are not silently equipped. These 80 exact rows have
no skill attack-time multiplier, extra attack time, cooldown/stored uses or
mana cost. For the verified bare-weapon case the rate now uses the selected
main-hand native `attack_time`, not the action's synthetic cast time.
All 48 eligible native base targets (15 bows, 7 one-handed maces, 18
two-handed maces, 8 quarterstaves) match exact PoB base-ID, class, weapon
Physical bounds and `AttackRateBase`. The three source files are SHA-pinned:
[bow.lua](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Data/Bases/bow.lua),
[mace.lua](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Data/Bases/mace.lua)
and [staff.lua](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Data/Bases/staff.lua).
Native milliseconds reconstruct two-decimal base APS via the same helper
as the repeatable attack engine. One completed ordinary use contributes
one landed primary hit, excluding all movement/approach time, extra hits,
crit, other damage and buffs, and all target or sustain assumptions.
Missing/mismatching weapon rate emits no DPS without suppressing the
independently verified base hit.

Native fixture: L90 Set I Crude Bow 6–9 physical gives **18.72–28.08**
base Physical contribution from Bow Shot, or **28.08 base Physical DPS**
at **1.20 APS**. Broadhead Quiver's exact separate +1–3 attack term is not
counted in either. Set II Wooden Club 6–10 gives **18.72–31.20**, or
**36.192 base Physical DPS** at **1.45 APS**, using a different action ID.
Empty selected set, unsupported innate mod, unique replacement, or
malformed set yields no result rather than picking the other hand/set.
This is not a full DPS or combat prediction.

Reproduce with `tools/export_default_weapon.py --check` and the installed
native catalog and pin archives. The supplemental seven SHA-checked v0.26.0
files and original notice come from the tracked offline archive in
`tools/fixtures`; no local install or network is consulted. The helper is independent from the prior
skill/build examples, from the repeated attack implementation, and from
the snapshot adapters.

## Trap source mismatch: don't route through the ordinary family

TrapTool is a verified two-handed weapon class and has native physical
weapon properties. Basket Trap 6–9, Heavy Trap 59–88 agree against pinned
[traptool.lua](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Data/Bases/traptool.lua).
The generated TrapTool ordinary grant is Shrapnel Trap, which is **not**
an ordinary player default attack: damage-disabled `ShrapnelTrapThrowPlayer`
places the device; separately ranked `ShrapnelTrapPlayer` does the attack
hit when triggered (rank 20 effectiveness 127%). Fire Trap separately has
398% / 100% physical converted to fire. Those coefficients are evidence for
the component, not evidence for the source of its weapon base.

[PoB PR #2749](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/pull/2749)
added crafting/import for Trap bases. The [unmerged follow-up #2801](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/pull/2801)
documents the missing exported Trap weapon predicates and broken Trap
bitmask, legacy throwing time, stored uses, trigger radius and rearm path.
The v0.26.0 child stat sets inspected have empty base flags. Generic
`CalcOffence` can read actor weapon fields for a valid weapon attack, but
that generic code is not an independent proof that these children take
that path. Existing reproducible headless evidence in the project
coordination record varied clean Basket/Heavy weapon bases, a known flat
local roll and an unarmed control on exact Fire Trap and Electrocution
Trap components separately from placement. None had actual numeric hit
output (not zero, not a basis for a scaling ratio).

The held weapon category and raw coefficient can be retained as separate
evidence. Detonation inheritance and DPS stay blocked until two exact
same-rank game-client component captures verify a selected-set variation,
plus separate local and wearer modifiers. Do not import generic PoB
trigger rate or repeated/rearming output in the meantime.
