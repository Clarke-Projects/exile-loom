# Ordinary augment resource evidence (PoE 2 1.0.0.4)
The native augment database preserves RePoE's exact released ID, target, global/local stat IDs, level and limit. The checked table pairs those fields with the exact numerics from the pinned ordinary source rows (seed-row fingerprints checked separately); tooltip prose is not parsed as a rule. No cooldown, immunity, temporary flags or uptake are inferred.

| Exact augment ID suffix | Ordinary Armour Mana regeneration | Wand or Staff Mana regeneration | Required level |
| --- | ---: | ---: | ---: |
| RuneManaRecoveryLesser | +12% | +20% | none in pinned source |
| RuneManaRecovery | +15% | +25% | 15 |
| RuneManaRecoveryGreater | +18% | +30% | 30 |
| RuneManaRecoveryPerfect | +21% | +35% | 50 |
| TalismanSpecial7 (Idol of Ralakesh) | **Helmet only**: +8% reservation efficiency of Minion Skills (not Mana or Spirit pool) | — | 50, one per active set |

All IDs are under `Metadata/Items/SoulCores/`. The resource keys are
`mana_regeneration_rate_+%` and `reservation_efficiency_+%_of_minion_skills`.
The four mana runes on martial items restore Mana on kill rather than as
regeneration; no kill cadence is assumed. The Idol's sceptre rule concerns
defences while a Companion is in Presence, not reservation. These are attached
to the selected item/weapon set. Two unlimited matching runes can coexist in
two ordinary Body Armour sockets; excess positions and Runeforged bonding are
not inferred. Below-level exact effects do not apply. Unknown rather than empty
sockets remain unknown for reservation estimates. Bonded Idol of the Pharisee,
bonded Rune of the Blossom, relative Spirit, conditional Ward, and local ES/Spirit
are not silently added. No save/backup schema changes.

## Rabbit Idol: item-local Spirit only
Released `Metadata/Items/SoulCores/TalismanRabbit` has ordinary **Sceptres**
target `local_spirit_+%` (+15, `local=true`), limit one per active set, no
explicit augment level requirement (the level-65 drop requirement is not an
equip requirement). The Body Armour target is item rarity and does not
contribute Spirit. The pinned source row covers its ordinary effect, not its
bonded Command cooldown modifier.

[PoB2 v0.26.0 Item.lua L2600–2603](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Classes/Item.lua#L2600-L2603)
combines all local increased Spirit on each item's own base before
integer conversion. [Its Rabbit Idol table](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Data/ModRunes.lua#L10320-L10349)
confirms the +15 Sceptre effect. All 16 shipped pinned sceptre base records have
exactly 100 Spirit (PoB2 source snapshot in `draft-base-extensions.json`),
so an integer local roll yields the same whole number under floor or nearest.
No rounding for other base categories or future bases is inferred here.
The wearer-wide increased Spirit then scales the sum once (see
[PoB2 CalcPerform.lua L1600](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Modules/CalcPerform.lua#L1600)).
With base 100 Spirit, a local +65% affix and Rabbit Idol, the selected sceptre
contributes 180 Spirit. With another +30 flat from campaign and +4% wearer-wide,
the final pool is 218 (floor of 218.4), not 232 (which would result from
mistaking the socket's +15% for a wearer-wide modifier).
