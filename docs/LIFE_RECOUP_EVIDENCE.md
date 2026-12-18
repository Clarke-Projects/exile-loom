# Life recoup: known modifiers, not a recovery forecast

`calc::life_recoup::evaluate` accepts exact allocated passive rows and the
caller's checked selected-weapon-set gear context. `evaluate_snapshot` also
requires authoritative allocated lines and independently verifies the
bundled equipment projection. No generic capture tooltip or arbitrary
`stats` field is numeric roll evidence.

The report separates wearer from minions, and general damage taken
recouped as Life from the **additional** elemental-only contribution.
Increased recoup speed is a separate stat, never added to recoup percentage.
The module reports known subtotals and provenance; it neither converts a
hit into recovery nor estimates duration, recovery/sec, or uptime.

Exact native item keys in the pinned 1.0.0.4 SQLite seed:

- `damage_taken_goes_to_life_over_4_seconds_%`, e.g.
  `mod:DamageTakenGainedAsLife5` (22–24%); the historical key name is *not*
  evidence for a current duration.
- `elemental_damage_taken_%_recouped_as_life`, e.g.
  `mod:ConquerorsBodyArmourManaRecoupFromEle1` (15–20%; exact stat key and
  tooltip agree on **Life** despite the internal modifier name).
- `recoup_speed_+%`, e.g. `mod:UniqueHeartPrefixRecoupSpeed` (8–14%);
  this identity does not validate any selected unique roll.

Untyped item descriptions, unchecked unique rolls, nonselected effects,
charges, chance, weapon-set or conditional effects, damage **prevented**,
individual elemental/physical-only source rules, and flask/charm activity
are excluded, not treated as zero-valued perks. An active exact
Necromantic Talisman route prevents counting the amulet as wearer recoup;
no minion ownership move is inferred. Minion recoup is counted only where
the pinned text explicitly says that recipients are minions. Life recoup
is not Energy Shield recoup; for allocated Glazed Flesh only the
explicitly stated Life share is considered here.

The Frostguard route fixture records independently checked official node
IDs and template lines, including Regenerative Flesh's **separate** 8% to
the wearer and 15% to minions. The route has 60% general wearer Life recoup,
20% additional elemental-only and 61% increased recoup speed. An exact
24% Lunar Amulet roll raises general to 84% without affecting the other
buckets. No character sheet or saved profile is changed by the module.
