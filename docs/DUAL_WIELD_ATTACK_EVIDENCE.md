# Exact dual-wield-only attack contributions

The [GGG 1.0.0 full-release notes](https://pathofexile2.com/community/post/683/comment/1453)
distinguish alternating weapons from making two separate hits with one use.
The note about average attack speed does not establish a damage average.
This calculator assumes neither a rotation nor a rate.

The first verified **dual-wield-only** cuttable row is Gladiator's Prowess:
`Metadata/Items/Gems/SkillGemGladiatorsProwess`, active action
`GladiatorsProwessPlayer`, stat set `Strike`. Independently read the exact
`DualWieldOnly` type, the both-weapons flag, and matching per-rank damage
coefficients from pinned RePoE 1.0.0.4 and PoB2 v0.26.0
`pob/src/Data/Skills/act_str.lua`. Rank 1/20/40: 50% / 156% / 414% per
weapon, respectively. Both hands use their own local rolls. The graph
does not add the two hits or resolve critical strikes or mitigation.
For this row the supported setup is an ordinary one-handed sword in each
hand of the same selected weapon set. Special equip rules permitting
different pairings are not modeled.

Unverified cases remain separate:

1. Gladiator's Prowess **Explosion** and **Sand Disks** have their own
   coefficients but no verified hand rule. Neither is included in the hit
   subtotal or automatically activated from charges/Parry/stance.
2. Shadow Assault and Perforate have position-specific both-hand flags.
   The flags do not establish which hand performs each non-both-hand
   strike or the effect of interrupts; do not aggregate a combo.
3. Item-granted Mace Strike has explicit alternation in the raw
   `MeleeMaceMacePlayer` description. It is not a cuttable gem and is not
   included by this change. Modeling it would need the exact equipment
   grant route and matched action/rank evidence, not inference from a
   generic default-action label.
