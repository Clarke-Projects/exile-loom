# Remnants: static evidence, not a simulator

`docs/evidence/remnants-1.0.0.4.json` indexes 24 active actions (398 matching
action/ranks) and 12 support actions in the project's pinned RePoE PoE2
1.0.0.4 active/support gem SQLite tables. Source: the project's exact
[RePoE PoE2 export](https://github.com/repoe-fork/poe2), not current live
tooltips. The exporter checks both database hashes **before** reading; each
entry records its exact source row hash, native gem and action IDs,
support eligibility data where present, and unmodified tooltip text. To
reproduce:

```sh
tools/export_remnant_evidence.py data/poe2-1.0.0.4-native-seed-v1 output.json
cmp output.json docs/evidence/remnants-1.0.0.4.json
```

The inclusion criteria are explicit: released records with a source action
type/rule for remnant generation or sharing, or exact remnant-related prose.
Keep action IDs scoped to gem IDs: the same action can appear under multiple
gems, and the active and ascendancy Remnants of Kalguur are separate IDs.
The index keeps all unconditional lines attached to selected actions but only
matched **full** ranked stat sets, not whole rank records. A missing line
means no indexed evidence, not a zero or an inferred effect. Effects supplied by
a distinct action (for instance Transmutation Explosion's damage), separate
buffs, passives, and item mechanics are outside this active/support index.
An indexed tier-0 row or a generated-by tag alone establishes neither
selectability nor game mechanics. Keep lineage eligibility distinct from
ordinary cutting tier.

## Verified static distinctions

| Source | Explicit trigger or generation constraint | Verified effect per pickup or other static evidence |
| --- | --- | --- |
| Life Remnants, rank 20 | 25% chance on enemy kill; on hit, no more than once every 3 s | 410 Life per remnant |
| Mana Remnants, rank 20 | 25% chance on killing an enemy affected by an elemental ailment; on critical hit against such a target, no more than once every 2 s | 281 Mana per remnant |
| Remnants of Kalguur, rank 20 (both exact variants) | 25% chance on kill; 50% chance on immobilisation, no more than once every 3 s | 205 Runic Ward per remnant |
| Sanguine Revelry, rank 20 | On hit against a bleeding enemy, no more than once every 2 s; on killing a bleeding enemy | 9 Rage, plus 1.5% max Life recovery per 5 current Rage; no order-of-operations assumed |
| Rip | Supported skill deals a killing blow to a bleeding enemy | 10% increased Life regeneration rate for 8 s per collected Blood Remnant, source cap 100%; no overlap assumed |
| Selfless Remnants | Requires `GeneratesRemnants`; excludes `RemnantCannotBeShared` (e.g. Grim Feast) | When collected, applies the supported skill's remnant effect to allies in Presence **instead of** the player; does not establish who physically collects it |
| Explosive Transmutation | Triggers Transmutation Explosion on picking up a remnant | Pickup trigger, not a generator; no hit/cadence derived here |

Other indexed lines distinguish effect magnitude (Potency/Resonance),
pickup reach (Harmonic/Magnetic), and additional spawn chance (Abundant).
Neither nominal spawn cooldown/probability nor an extra-remnant chance is
a measured pickup rate. There is no assumed enemy count, kills, criticals,
ailment uptime, travel/pickup rate, ally availability, Fury/Rage state,
Presence uptime, trigger rate or damage, regeneration uptime, stacking
model, or automatic addition to combat stats.
