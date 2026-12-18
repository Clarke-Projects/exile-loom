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
