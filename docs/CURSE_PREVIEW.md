# Curse evidence and a single explicit target scenario

T9 displays the base curse lines for the exact gem ID, action ID, stat set
and rank. The source selector is the pinned **RePoE 1.0.0.4** skill-gems SQLite,
not the mutable upstream URL. The projection records its exact database hash
and individual row hashes. Regenerate with `tools/export_curse_preview.py
data/poe2-1.0.0.4-native-seed-v1/skill-gems.sqlite crates/calc/src/curse-ranks.json`.
The native catalog test compares all 400 action/rank rows to the pinned
source (10 `AppliesCurse` actions × 40 ranks).

- Catalog effects include curse delay, radius, duration and rank-specific
  enemy level limits where provided. Enfeeble damage, Temporal Chains slow
  and expiry, Vulnerability armour, Dominate minion mechanics, Repulsion
  Fragility, and the tier-0/non-cuttable elemental curses are evidence only.
- An optional target scenario uses only a single cuttable resistance-reducing
  curse: Elemental Weakness or Despair. Choose a rank manually; if its exact
  line limits enemy level, enter that level as well. The rank's exact base
  reduction is subtracted only from applicable entered pre-curse resistance
  values. Unknown inputs stay unknown, with no silent min/max clamping.
- This is one explicitly active, pre-critical hit scenario. The base
  reduction is not scaled by gear or supports, boss state, or curse
  magnitude. The app does not infer a base resistance, resistance caps,
  armour reduction from curses, application, expiry, stacking, or sustained
  DPS. It does not change model results, builds, or any MCP interface.

Sources: [RePoE PoE2 game-data export](https://github.com/repoe-fork/poe2)
for the pinned exact catalog. [GGG 1.0.0c patch notes](https://pathofexile2.com/en/community/post/12865)
distinguish the changed **monster** version of Vulnerability; this is not
evidence for applying a player's curse to an entered target. No live patch
claim is made from the pinned ranks.
