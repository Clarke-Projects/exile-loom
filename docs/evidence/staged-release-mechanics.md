# Staged visible spell hits

All 40 Fire bases and intrinsic crit values match the pinned RePoE and PoB2
v0.26.0 rows for Flameblast and Volcano. Only the player release explosion
or eruption is projected. Volcano projectiles and slams remain separate.
The selector is an explicit scenario, never an equipped-build edit.

The modifier on Flameblast uses full stage count: PoB's data maps the
per-stack stat to one MORE modifier keyed by FlameblastStage. The reviewed
CalcActiveSkill.lua publishes the full applied count independently from
StageAfterFirst. ModStore.lua multiplies the one modifier's value by the
counter before it is applied. Stage 1 is thus 175% of base; stage 10 is 850%.
For Volcano, the exact RePoE stat/tooltip and matching PoB constant say
per **additional** stage. The first stage is unscaled; stage 4 is 550% of
the eruption's own Fire base. These are not repeated per-stage compounding.

The portable audit replays skill values from the two established archives.
The archived skills do not include PoB's engine modules. Their exact hashes
and semantic assertions are retained in the exporter. For a full raw
engine replay, place the pinned `CalcActiveSkill.lua` and `ModStore.lua`
in one private directory and run:

```sh
python3 tools/export_staged_releases.py \
  --pob-archive "../My build/skill-editor/pob-skill-sources.tar.gz" \
  --repoe-archive "../My build/poe2-data/source_snapshot.tar.gz" \
  --pob-engine-dir "$POB_ENGINE_DIR" --check
```

This does not model actual release cadence. Flameblast's 250 ms listed unit
is not a whole cycle; the pinned skill also has a minimum channel time and
a separate end animation override. Volcano's 800 ms listed unit similarly
does not determine the effective cycle. Quality, cast speed, resource
behavior, targets, crit weighting, coverage overlap and ailment rates are
not inferred by this base scenario.

## Worldcutter: unenhanced Strike only

The raw, pinned WorldcutterPlayer primary stat set has three stages and
150% more damage per **additional** stage. The portable replay checks
the exact RePoE grant, the primary Strike and two-handed sword requirement
in PoB, and all 40 matching rank coefficients against the shared weapon
table. At recorded rank 20, 2.90 × a verified local weapon range becomes
7.25 × at stage 2 or 11.60 × at stage 3, before skill-hit display rounding.
The player's checked local weapon rolls are included; unrecorded rolls,
global scaling, supports, crit, coatings and the Blood/Sand variants are
not projected by this subtotal. No default stage or release cadence is
implied.

Timing scope: pinned PoB's CalcOffence.lua only models a Flameblast
channel phase from stage count and adjusted speed, not release-to-release.
It does not map Flameblast's raw minimum/end animation constants to a
verified complete cycle. Volcano's start/end and stage-duration constants
do not establish where the first stage lands relative to those phases.
The modeled hits therefore do not acquire a DPS number.
