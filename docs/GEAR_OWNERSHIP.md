# Equipment ownership and the T8 redirect

A calculation receives one selected weapon-set projection or a recorded snapshot; the snapshot is never relabelled as Set I. Row slot identity is distinct from the persisted loadout key. The current mechanic still treats ordinary item bonuses as wearer-owned, and reads only explicitly supported grants for minions. A minion-only effect on the player's equipment is not equivalent to equipping that item on the minion.

The native Character Stats sheet and its derived ratings use the same scoped input as native shared skills. The legacy planned Entangle, Vines/Storm, minion, recovery, requirement, armour/evasion and freeze reports enter through the checked recorded boundary. Checked snapshots reject duplicate, missing and unknown slots. The boundary does not authenticate modifier rolls; existing provenance and exact-roll gates remain in each consumer. Historical observed in-game sheets remain evidence, not recomputed equipment.

## Necromantic Talisman

The official tree pin `73854d1d3484e99dac5a4f82f3b6e0ab9ee45c18` supplies keystone 39935. The omission warning matches its exact ID, name and stat line, including the native display variant. Path of Building Community PoE2 v0.26.0 [moves the amulet modifier list off the player](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Modules/CalcSetup.lua#L1518) and [puts it in the minion modifier DB](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Modules/CalcPerform.lua#L1274). Its item-granted skill collection is separate. This does not establish that item-granted skills, instilled passive allocation or effect conditions can be redirected with the same numeric transform.

| Check | Evidence or open requirement |
| --- | --- |
| Canonical no-keystone draft/snapshot | Preserve existing readouts and exact weapon-set inputs. |
| Scoped gear ownership | One slot at most; no merge across weapon sets; exact known slot IDs; original save schema unchanged. |
| Allocated node 39935 | Draft and snapshot show the exact omitted effect; same-name/different-ID and same-ID/different-text are not accepted as the rule. |
| Planned Lunar Amulet transfer, off/on/off | **Open**: wearer loses raw +50 Spirit, +189 flat Mana, +45% increased Spell Damage, +24% increased Cast Speed, +3 spell rank, +39 Crit Damage Bonus; compare to the unmodified snapshot and restore all values on deallocation. Test exact player resources and rank, not just DPS. |
| Recipient applicability | **Open**: a spell minion can use applicable generic spell/cast modifiers; a physical basic attack cannot. Crit bonus must not be duplicated or granted to the player. Gem-level properties must not leak back to the player's summon-gem rank. |
| Both sets; shared body slots | **Open**: persisted route-set selection must drive redirect eligibility while the same amulet remains visible in Equipment. |
| Reservation, granted and instilled effects, conditional effects | **Open**: resolve independent provenance, characterize behavior from source and in-game/PoB evidence, and reject unsupported recipients instead of inventing results. |

Full general transfer remains unmodeled. The limited native saved-workspace opt-in is documented below.

## Checked recipient-effect projection

The ordinary minion damage paths (normalized native groups, exact bound Spectre
and legacy recorded minions) now consume one typed recipient router. For
wearer-owned equipment it recognizes only the same proven explicit minion,
shared global and wearer-Presence modifiers; a wearer-controlled condition is
not reused for an already-minion-owned modifier. Source traces remain tied to
the original code and item.

The same arithmetic has a neutral owned-minion fixture: base 100–200, base
10% crit, +10% generic damage, +40% spell damage, +50% physical damage,
+24% cast speed and +25 Crit Damage Bonus. It checks physical basic attack
160–320 (270 crit-weighted mean), cold spell 150–300 (253.125 mean), and
restoration to 100–200 (165 mean) with ordinary wearer ownership. Cast speed
does not become attack speed. This is a recipient arithmetic test, not a
claim that the UI applied an amulet transfer.

Exact item stat IDs are applied directly; the router does not construct
minion-prefixed codes or infer ownership. Recipient Mana, Life and Spirit
are not projected by the hit calculation. Player gem-rank properties are
not transferred into a minion-action rank. Direct item skills/instills
are separate evidence and cannot enter the numeric stat route. Unknown
condition/local/rank/resource projections are explicitly unavailable, not
zero-valued verified modifiers. No new player/minion totals are shown for
Necromantic Talisman until an entire checked transfer is possible.

### Intrinsic Spirit header is not a transferable global affix

Pinned PoB2 v0.26.0 [Item.lua, lines 2600–2603](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Classes/Item.lua#L2600-L2603)
builds the Spirit header from intrinsic Spirit and local rolls. [CalcSetup.lua,
lines 1664–1665](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Modules/CalcSetup.lua#L1664-L1665)
adds that header to the character independently of its earlier ownership
redirect for the amulet modifier list. Therefore a future T8 implementation
must not move an item's property/header by the same rule as a global affix.
An unverified or already-final captured header is not an implicit mod and must
not be scaled again.

The pinned planned fixture distinguishes all three sources: Clasped Sceptre
100 base and 38% local, versus Lunar Amulet's exact +50 global stat with **no**
Spirit header. The regression suppresses global scaling and isolates changes:
zeroing the amulet stat removes exactly 50; zeroing the sceptre local roll
removes exactly 38; zeroing both removes 88; changing only the sceptre's
base from 100 to 150 adds exactly 69. These are native ordinary resource calculations,
not a claim that transferred Spirit can be used by a minion. Fractional local-header
rounding is separate: PoB rounds 110 × 1.38 to 152; the current native helper floors
it to 151. This structural test deliberately uses integer products, without changing
the rounding rule or claiming in-game parity for that fractional case.

### Atomic ownership resolution (verification only)

A checked resolution consumes the exact active allocated rule and one proven
item slot from that same weapon set. A known-empty slot is not an unrecorded
one. Alternate-set allocations are ignored when definitively inactive and
blocked when a recorded snapshot cannot identify their active set. Bad
identity, repeated active rules, incomplete item evidence, unverified local
modifiers, ranks, resources, item grants, and instills cannot produce a
partial actor view. The resolver returns the offending source instance IDs.
Distinct source instances of a repeated numeric stat can be retained once
each; duplicate instance IDs are rejected.

The neutral native minion regression consumes the plan in the existing hit
arithmetic. It checks off → on → alternate set → off with exact attack and
spell readouts. Its test-only header remains on the wearer side; it does not
become an inferred global Spirit roll or disappear with the moved modifiers.
The real planned amulet numeric rows still block on global Spirit, maximum
Mana, and spell gem rank. Live equipment/player/minion and Spirit panes
still report outside-scope effects as unavailable; see the native opt-in below.

### Native saved workspace opt-in

The native saved Character Stats/Spirit and shared Overview/Skill Gems
calculation paths now use the same selected-set item projection. This is
not the archived reference or captured character engine. It does not change
inventory, crafting, persisted workspaces or item display. The authoritative
route must allocate the exact shared keystone. The position must be known
empty or the whole item evidence must be verified before an ownership
change can become calculable.

First live coverage: released ordinary amulets with empty base actor
properties and no item-granted skills or socket/augment evidence; exact
local prefix/suffix cap evidence stays with the item and is not an actor
modifier. Unconditional spell damage is the only transferred numerical
stat in this scope. Catalog IDs and exact typed values are checked; unlock
logic does not branch on a particular item display name or base ID.
Any other effect prevents both the old wearer calculation and a partial
minion transfer from being displayed, with the original effect ID reported.

Positive regression: Dusk Amulet `FourAmuletLake1` in the pinned base DB
(`AmuletImplicitPrefixSuffixAllowed1`, +1 prefix and −1 suffix capacity)
and real Magic craft `mod:SpellDamage1` in pool 620, exact 14 within 9–14.
The persisted fixture exercises both weapon sets, an independent no-amulet
player control, ordinary wearer versus checked Frost Mage action output, and
unchanged raw equipment/backup. Lunar Amulet's unresolved native Energy Shield
implicit explicitly blocks the native calculation. The archival planned
Lunar Amulet does not opt in or gain any new assumptions.
