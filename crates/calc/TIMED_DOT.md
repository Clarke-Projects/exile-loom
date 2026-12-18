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
