# Runic Ward: action costs and limits

The pinned native 1.0.0.4 gem catalog already contains structured
`effects[].levels[rank].costs.Ward` and `WardPerMinute` values. They are
not derived from text. The common skill-resource report reads each action
independently. The native Skill Gems readout shows its action name,
Ward per use or per minute (with the equivalent per second), and an explicit
base-only notice. Do not sum parent and triggered child rows: they are different
actions and the data alone does not establish when the child is paid.

## Reproduced source inventory

`tools/audit_ward_costs.py` opens both SQLite catalog modules read-only, verifies
their manifest hashes and the exact local RePoE/PoB input archive hashes, checks
each gem's `grants_skills` owner linkage, and compares the underlying RePoE
`rep-skills.min.json` action rows. The PoB v0.26.0 archive provides an independent
projection check, not independent game captures. It contains exact matching
numeric cost rows for **920/960 ranked costs**. All **960/960** agree with the
RePoE archive; the discrepancy is source coverage: PoB has the support
`SupportConcussiveRunesPlayer` but not its paid child `ConcussiveRunesPlayer`
(40 ranks). There are **24 ranked actions** (22 skill, two support-granted
children), 40 ranks each, plus **four static zero-base action rows**. Variant
actions with similar names have independent exact identities.

Examples, base rank 20:

| Action | Listed cost | Keep separate |
|---|---:|---|
| Skyfall | 135 Ward/use | Glory and Verisium conditions |
| Wardbound Minions | 59 Ward/use | Extra minions from Ward spent |
| Hollow Shell | 13 Ward/use | Pulse separately spends 100% of current Ward |
| Rain of Blades | 59 Ward/use | Triggered attack has its own listed 27 base Ward |
| Repulsion | 32 Ward/use | Shockwave has its own listed 15 base Ward |
| Runic Reprieve | 780 Ward/min = 13/s | Separate 20%-of-maximum eligibility and extra loss on block |
| Animus Splinters | 0 static base Ward | Not a free action: socketed Life/Mana costs generate extra Ward cost |

The replay JSON is the full action inventory, including action IDs and raw
static costs. From the project root (or pass the equivalent source paths):

```sh
python tools/audit_ward_costs.py \
  --catalog data/poe2-1.0.0.4-native-seed-v1 \
  --repoe-archive '../My build/poe2-data/source_snapshot.tar.gz' \
  --pob-archive '../My build/skill-editor/pob-skill-sources.tar.gz'
```

## Explicitly not modeled

- Ward is not an alias for Mana, Spirit, or an observed item-header subtotal.
  Current Ward, maximum Ward, and per-second recovery are separate quantities.
  This view does not claim affordability, regen, depletion, or sustain.
- Outside the linked-base exception below, extra costs remain unmodeled:
  Olroth's Conviction +500 flat; Animus Splinters +100% of Life/Mana cost;
  Runic Infusion and Olroth's Hubris +20% of maximum Ward. No effective total,
  stacking, timing or triggered child Life/Mana cost is inferred.
- Fist of Kalguur conditionally spends 150% of Life/Mana cost **if possible**
  to boost a slam; Healing Runes loses up to 10% of maximum Ward each pulse.
  Leylines depletes Ward while on a Leyline; Eternal March spends up to a ranked
  cap to revive minions. These are not unconditional cast costs.
- Animus Exchange and Remnants of Kalguur *grant* Ward. A grant is not
  regeneration and is not subtracted from the base cost. Likewise, a Ward
  prerequisite (Runic Reprieve's 20%) is not a percent payment.
- The HTML Character Stats script labels recorded Ward, reads item headers and
  certain flat sources, and has a stat-source drilldown. Its HTML mentions of
  regeneration, efficiency and recently damaged Ward are not evidence of an
  executable Ward skill-cost/sustain model. Do not use prose matches in generated
  catalog or passive content as arithmetic evidence.

## Verified linked-base exception: Runic Extraction and Scouring Flame

The Skill Gems page can show a separate *PoB-calculated extra component*
when the saved group has exactly one eligible link and one unambiguous,
direct upfront action with flat rank costs. It uses exact support/action
IDs and checks released status, tags, linkage, rank, units, and 100% support
cost multiplier. It does not change the base cost display or any Mana, Spirit,
or damage result. Every other support combination, proxy, child, channelling,
reservation/percent resource and character-modified total remains out of
scope. Zero flat Life and Mana yield zero for this component, not a free cast.

Pinned Path of Building v0.26.0 commit
[`3d6df1a6600976d50131baa5698e606f31e51db5`](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/tree/3d6df1a6600976d50131baa5698e606f31e51db5):
[generated cost types](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/3d6df1a6600976d50131baa5698e606f31e51db5/src/Data/Costs.lua#L1-L37)
use unit divisor 1 for flat Life, Mana, and Ward;
[the stat map](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/3d6df1a6600976d50131baa5698e606f31e51db5/src/Data/SkillStatMap.lua#L1957-L1960)
maps the percentage to separate Mana and Life contributions. The
[cost evaluator](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/3d6df1a6600976d50131baa5698e606f31e51db5/src/Modules/CalcOffence.lua#L2367-L2504)
first transforms the resource bases, then independently rounds the percent
contributions before generic modifiers apply to Ward. The very narrow
single-link scope makes those extra stages neutral and never guesses a
real-character total.

Exact isolated PoB outputs: rank-20 Fireball 104 Mana and no Ward without
support; with Runic Extraction **21 extra Ward**; with Scouring Flame
**26 extra Ward**. With input 7 Life and 7 Mana at the 20% rate, the
independently rounded additions are 1+1=2, not round(2.8)=3. The native
test uses an actual Build/Skill Gems group and also verifies no number with
a second support or an unsupported multi-action parent.

Optional differential replay: use
`tools/fixtures/ward-cost-order-probe.lua /path/to/CalcOffence.lua` under
`luajit`. Verify SHA-256
`5b18008c04098b77008700dd4f2be1270922209df944200b8a8661b3bf84a30a`
against the exact linked file first. The proof invokes only the pinned
cost block with explicit synthetic inputs; it is not a full PoB UI run.
Offline `tools/audit_ward_costs.py` separately verifies the pinned raw
support effects, positive/negative types and rank fixtures.

## Blockers to model next

- **Olroth's Conviction:** RePoE's exact
  `SupportOlrothsConvictionPlayer` constant is `base_ward_cost_+ = 500`.
  PoB's v0.26 statset also declares it, but neither that statset nor the
  global [skill stat map](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/3d6df1a6600976d50131baa5698e606f31e51db5/src/Data/SkillStatMap.lua)
  maps the ID to the actual cost stage. The
  [stat application loop](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/3d6df1a6600976d50131baa5698e606f31e51db5/src/Modules/CalcActiveSkill.lua#L80-L111)
  does not merge an unmapped stat. Simulator output is not evidence that
  the game ignores it or adds it at any particular step.
  Record matched rank-20 tooltip/one-action Ward balance for Triskelion
  Cascade (155 listed Ward), with and without Olroth's Conviction, then
  repeat with independently verified legal generic less-cost and
  Ward-efficiency modifiers. For example, 40% less if legal on that link
  combination would distinguish two upstream candidate stages, 393 vs 593,
  not establish either result a priori. Add Ancestral Cry (44 listed Mana,
  compatible type but no Ward base) to prove introducing Ward as a separate
  resource; Rain of Blades (excluded indeterminate empowerment) and Entangle
  (no empowerment) must not accept/apply the support. Do not separately
  charge a triggered child.
- **Active resource transformations:** the PoB code separates Reservation
  Becomes Cost from Life/Mana conversions and handles different units
  distinctly. It does not establish a generic Spirit-to-Ward conversion.
  Capture one selected actor/action/set and each resource before and after
  enabling the specific transformation. Keep reservation, pool and spend
  ledger separate; do not aggregate a parent's activation and triggered
  child or use displayed Mana after unrelated modifiers as the percentage
  basis.
- **Regeneration:** the pinned
  [game constant](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/3d6df1a6600976d50131baa5698e606f31e51db5/src/Data/Misc.lua#L149)
  is 300% of maximum Ward per minute. PoB [initializes that as 5%/s](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/3d6df1a6600976d50131baa5698e606f31e51db5/src/Modules/CalcSetup.lua#L972)
  and [models regeneration, degen and flat recovery separately](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/3d6df1a6600976d50131baa5698e606f31e51db5/src/Modules/CalcDefence.lua#L1677-L1718).
  A current build needs a proven maximum Ward, not an item subtotal; then
  check initial delay and recovery suppressors from clean no-hit recovery
  versus recovery after a Ward-damaging hit, while on a Leyline, and while
  using Runic Reprieve. Record the max and the current value/time trace.
  Grants from discrete events and recently damaged flags must not be
  treated as always-on regeneration.
