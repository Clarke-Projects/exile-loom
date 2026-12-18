# First-target projectile cadence audit (native release pin)

Independent data only. This file does not enable any new runtime display
or combine projectile and terrain hits.

## Scope

- Frostbolt `Metadata/Items/Gems/SkillGemFrostbolt` has one released,
  cuttable action `FrostboltPlayer`; Projectile is the first-target
  ordinary cast component, not the terrain-created Explosion.
- Cooldown and charge/reload conditions are absent from this action's
  source. Alternate quality can increase later damage after piercing;
  the contract is only the first target hit by the primary projectile.
- Base cast time 800 ms and 12% critical chance are independently checked in
  the two pinned sources. Every one of 40 Projectile Cold ranges matches
  RePoE, PoB and the packaged native skill database.
- Rank 20 fixture: first-target Cold 144–216, mean 180 before crit.
  Under the existing shared calculator's unmodified +100% critical damage
  bonus, expected hit 201.60 at 1.25 casts/s = **252.00 first-target-primary
  hit DPS subtotal**, with all support/gear/passive modifiers absent.
  The same native detail includes 230–344 terrain Explosion; it cannot
  change the 252.00 subtotal. No projectile overlap, travel, target
  uptime, second pierced target, supports that add extra actions or crit
  rolls, or damage to objects are inferred.
- Negative fixtures for a future runtime adapter: incorrect effect ID,
  non-released/uncuttable host, unknown support, cooldown, charge/stored uses,
  missing exact level, or duplicate/replaced Projectile component suppress
  the rate; Explosion alone is never a substitute.

## Breadth screening, not an unconditional allowlist

On the installed native database and `9cc433f` attack curve pin, join exact
native cuttable released gems with one action to exact RePoE actions. There
are **33** single-owner cuttable `Spell+Hit` rows and **76** single-owner
cuttable rows among **120** checked weapon curves. A strict first pass on the
spell rows (manually cast, one stat set, exact rank-20 hit, no reservation,
cooldown, channel, proxy, minion, duration, stages, charges, reload or
sustained tags) yields five superficial candidates, all rejected for
unqualified rate: Arc consumes infusion; Detonate Dead requires a corpse;
Eye of Winter emits many shards; Hexblast requires and consumes an active
curse; Lightning Conduit depends on Shock and conditional near-target
backflip. Frostbolt is preferable because its explicit *primary* component
is provable separately despite the secondary terrain stat set.

The comparable weapon screen gives **15** superficial candidates (allow
the Duration tag for ancillary utilities, then inspect each exact
statset rather than treating an admitted tag as cadence proof). The most
tempting next bow hit, Electrocuting Arrow, has a single impact component and
verified +10% skill attack speed, but its source stat
`electrocuting_arrow_%_damage_gained_as_extra_lightning_on_debuffed_target`
adds 20% gained as Lightning on previously rodded targets. The hit itself
can apply the rod. Do not equate the clean unrodded hit × bow rate with
sustained same-target DPS. Rake has a 0.4-second ranked attack-time addition
and an explicit conditional step; Twister repeatedly hits; Freezing Salvo
spends passively stored seals; Cull the Weak and Killing Palm can continue
on kill; Hammer of the Gods gates on Glory; Leap Slam and Thunderous Leap
have travel/contact semantics; Skewer's targets have a conditional immunity
and dual-wield branch; Wave of Frost conditionally primes a freeze and
moves; Whirling Blades permits several hits, including an Ambush branch.
Armour Breaker, Gale Strike and Storm Wave already have reviewed rules.
None of the screen survivors is enabled merely because it has a cast or
attack time.

Re-run `tools/export_repeatable_projectile.py --check` with the exact native
catalog directory and pinned RePoE/PoB input archives to verify the generated
data. This replay does not query any live build or network.
