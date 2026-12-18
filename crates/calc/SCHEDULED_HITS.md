# Scheduled hits from one source

The verified period belongs to the exact effect's hit, not the creation cast
and not a replay of the character's encounter.

- **Orb of Storms passive bolt:** every 4.0 s, separate from the 0.8 s base
  placement cast. Level 20: 14–260 base Lightning, 10% base crit. One active
  orb selects one in-range enemy. Nearby spell casts can cause additional bolts
  and all bolts share limits; neither cast-triggered bolts nor chains are
  included. The source lists 12 s duration and a six-bolt limit; neither
  fixes the order of the first/last tick, so no lifetime count is calculated.
- **Ball Lightning ordinary discharge:** hits enemies in range every 0.2 s,
  separate from its 1.0 s base cast. Level 20: 6–119 base Lightning, 9% base
  crit. This applies only while a single uninfused ball remains in contact
  with the same enemy; the raw stat specifically names hitting enemies *in
  range*, not a global event that is distributed across selected targets.
  The moving projectile itself does not hit. The explosion and ignited ground
  from Fire Infusion, multiple projectiles and actual travel/contact time are
  excluded.
- RePoE for these two effects supplies distinct static periods and describes
  recipient selection; the native seed confirms the complete action and
  ordinary hit rows. PoB2 v0.26.0 matches all 40 ranks per hit and the exact
  period. The source gate reproduces the JSON; no default cast-time fallback.
  Thunderstorm is disqualified: its 0.35 s nominal global interval has
  variance and a 0.5 s per-enemy hit prevention window.

Pre-mitigation hit damage/sec appears only after confirmation of the native
scenario; it is a crit-weighted, verified hit subtotal divided by source
period. It does not include enemy mitigation, player cast-spamming,
unmodeled Area modifiers, enemy uptime, pure alternate hits or encounter DPS.
