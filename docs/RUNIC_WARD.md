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
- Static extra costs are identifiable but not applied in this view:
  Olroth's Conviction +500 flat; Runic Extraction and Scouring Flame +20%/+25%
  of Life and Mana cost; Animus Splinters +100%; Runic Infusion and Olroth's
  Hubris +20% of maximum Ward. None is a reason to run the Mana calculation
  as a Ward cost calculation. The archive alone does not prove ordering,
  rounding, stacking, eligibility/payment timing, or the effective child
  Life/Mana cost.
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

Next narrow modeling candidate: pin the flat +500 support's exact stacking,
ability compatibility, and cost rounding against checked simulator or same-rank
game measurements, including a positive known Ward action and an unsupported
action. Verify a separate max/current Ward model before offering affordability.
