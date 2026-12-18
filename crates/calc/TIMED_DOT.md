# Timed direct damage over time

One verified application is scored, not a series of casts. RePoE 1.0.0.4 pins
the action, damage stat set, rank and displayed base duration. PoB2 v0.26.0
`pob/src/Data/Skills/act_int.lua` independently supplies the same base effect
durations (milliseconds) and application descriptions. The reviewed Lua member SHA-256 is
`3b56617bca91bb4b656bd8db25e9ed1bdd53cc8828cf2c8cfe214b06b0f5c666`:

| Direct skill action | Application | Base duration |
|---|---|---:|
| EssenceDrainPlayer | Debuff on one landed projectile | 4 s |
| ContagionPlayer | Original direct application to one enemy | 5 s |
| SoulrendPlayer | Baseline debuff on one landed projectile, without Decay | 0.8 s |
| ProfaneRitualPlayer | Enemy within one ritual for its whole duration | 2 s |

Only the unconditional Chaos damage-over-time component contributes. Decay
generation/consumption, Contagion spreading and its damage bonuses, Soulrend’s
conditional Decay damage, other applications, application frequency and
encounter uptime are never added. Overlap, replacement and caps are not
inferred. The duration is base × additive verified global skill effect
duration × verified Prolonged Duration support (one, not both tiers); no
unrecorded quality or conditional duration contribution is assumed. The UI
shows damage/sec while applied, this modeled duration, and their product
before enemy mitigation. An unresolved link withholds the single-application
calculation without erasing independently projected damage/sec.

The mandatory source-integrity audit runs tools/verify_timed_dot.py against
the pinned archives and native catalog. It compares all four shipped action
contracts, checks all 40 native rank rows per unconditional component, and
independently binds all seven allowed supports to their exact effect and
single stat. A changed duration, source/application, or support identity
fails the gate rather than trusting the runtime card text alone.

## Optional repeated successful applications

Only the original Essence Drain projectile debuff and direct, unspread
Contagion are enabled. The [game's Debuffs tooltip transcription](https://poe2db.tw/us/Debuffs)
says only the strongest same-type effect applies unless stated otherwise.
PoB2 v0.26.0 identifies these as named ordinary debuffs in its reviewed
`act_int.lua` rows, and its [damage-over-time engine](https://raw.githubusercontent.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/v0.26.0/src/Modules/CalcOffence.lua#L6264-L6315)
multiplies overlapping instances only for explicit stacking flags. The
source gate independently checks the exact two action IDs, named debuff
scope and absence of stacking/ground exceptions in the pinned skill file.

The user enters **seconds between successful applications** of the
same-strength effect on one unchanged target. For that explicit periodic
scenario, steady-state average damage/sec is the while-applied rate times
`min(duration, interval) / interval`; the uncovered time is
`max(0, interval - duration)`. This does not claim that a recast lands or
refreshes an expiring copy. It does not derive combat frequency from cast
speed, include first-cast delay, or combine Contagion spread, Decay, Soulrend,
ritual overlaps, buffs, enemy mitigation, or different-strength copies.
