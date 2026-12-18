# Pinned Spectre catalog

Exile Loom's **Codex → Spectres** tab is a read-only offline view of the project's pinned Spectre source. Search by visible name, exact native ID, tags or recorded capture location; filter by family, action type and recorded damage type; sort by name or Spirit; select an individual variant to inspect it. Identical display names are not shared identities. The active build and save data are not altered.

## Version, exact joins, and coverage

- The monster list is [PoB2 v0.26.0 Data/Spectres.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Data/Spectres.lua), SHA-256 `60dbf6517f8845868090d148e38ea3f858c8a1e368a7230c6cae4cb6b906c89d`. This exactly matches the pin in the existing planner's minion-data manifest. It is not a newer live wiki dataset.
- **609 unique native Spectre IDs / 611 source definitions.** Diretusk Boar's repeated ID is byte-identical. Filthy First-born's repeated ID differs only in source recommendation metadata, not in any published stat/location/action field. The exporter requires duplicate projections to agree and retains one variant per native ID. Same-name records with different IDs remain separate (for example 11 Chaos Zealots).
- **1,565 distinct action IDs / 1,565 exact joins** to active skills in the project's RePoE PoE2 1.0.0.4 archived `rep-skills.min.json`, SHA-256 `39ca1cded54ea2d097faceb079451169d8ddfdbcd13c4f19d9a7c81806ad267b`. This records 519 action IDs with static cooldown fields and 391 with nonempty labels from one of the pinned inputs. Some timing fields are zero or animation-driven, and some labels or types are absent.
- [PoB2 Spectre skill names](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Data/Skills/spectre.lua) are taken from the project's matching skill-source archive, SHA-256 `1fe29d11a5339c4a1ee13289794fe04fcf0ac078697efd7672b356f48498dbb3`; overlapping source timing and Attack/Spell classification are checked against RePoE. A differently named native game label is shown separately. No action gets joined by display name.
- PoB2 Spectre body fields supply the template, including distinct bound Spectre resistances and Spirit reservation before build modifiers. Examples: Plague Harvester has 84 Spirit, life multiplier ×2, fire resistance −30% and a 1.755 s template attack-time field; its exact dash skill has a declared 12,000 ms cooldown and animation-based timing. These are source attributes, not measured behaviour or an effective build result.
- Armour/evasion use the template multipliers directly, consistent with the [pinned calculator](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Modules/CalcPerform.lua); missing is not zero. Energy shield fraction refers to the source's base life. Movement is shown as a raw source value. Exact base life at a configured level, life regeneration, final modifiers, AI rotation, in-game bindability, encounter location verification and observed DPS are not inferred. No wider game-completeness claim beyond the pinned source.
- The [Spectre community wiki](https://poe2spectrewiki.com/), [historical Compendium](https://docs.google.com/spreadsheets/d/1oadXSCHczpyCgRxzTk3nRBeeOLlefZAzKM3ijwmWevY/edit?gid=0), and [PoE2DB](https://poe2db.tw/us/Bind_Spectre) remain supplemental research references. None is used to silently fill missing values in the pinned build or bundled wholesale.

## Action and damage filters

Choose **Attacks** plus **Fire**, for example, to find variants with at least one pinned action that satisfies **both** conditions. A Fire spell plus a different untyped attack does not match. The same filters are available wherever the shared Spectre browser is embedded. The detail pane lists recorded damage types and the exact source stat IDs per action.

There are **423 of 1,565** distinct actions with explicit damage-type evidence in the pinned stat sets. The exporter checks positive maximum base-damage, conversion and gained-as stat IDs. It disregards damage-disabled stat sets and does not report a base type fully converted away by that stat set. Names, damage-themed tags, visual effects, ailments, resistances and the absence of an alternative damage type do not qualify. Unrecorded basic-attack damage is not marked Physical by assumption. Missing evidence is not proof of no damage or no matching action in the running game. Filters do not model equipment, conditional effects, behaviour or final damage.

Examples checked against exact IDs: Cultist Archer's Rain of Spores has positive Physical-to-Chaos conversion on an Attack. Sea-tribe Caster matches Cold + Spell but not Cold + Attack. The Vault Lurker's poison/visual effect alone does not establish Chaos hit damage.

## Reproduce

Obtain the exact upstream `Spectres.lua` from the linked PoB2 tag. No internet access is needed once the three sources are local. From the Linux app directory:

```sh
python3 tools/export_spectres.py --verify /path/to/Spectres.lua \
  '../My build/skill-editor/pob-skill-sources.tar.gz' \
  '../My build/poe2-data/source_snapshot.tar.gz'
cargo test --locked --offline -p catalog spectres
cargo test --locked --offline -p desktop spectre_details
```

The Python extractor reads and hashes data without executing Lua. `--verify` compares deterministic normalized contents with `sources/spectres-v0.26.0.json.gz`; omitting it regenerates that projection. The catalog crate embeds the compressed data and verifies its normalized SHA before typed deserialization. The code is shared by Codex and Minions; no sidecar or data-path fallback is needed. This is a new domain projection, separate from the seed SQLite manifest. Release GTK QA uses `native_codex_spectres_search_filter_and_select`.

Only the small factual projection is included in this private bundle; raw third-party archives, descriptive community text and wiki images are not shipped. The original source includes Grinding Gear Games attribution and sits within the project's broader distribution/licensing review.

## Checked bound Spectre hit

On a draft's shared Skill Gems inspector (also embedded in Overview), bind the
monster by exact native ID and record the Bind Spectre gem's base level. A checked
**Basic Attack** card uses the same minion hit passives, equipped typed stats
and independently validated supports as other native minion hits. The result is
per hit, with no inferred count, frequency, overlap, animation/AI cadence or DPS.
Reservation remains on its own independent path. A bound monster without the
checked native action gets an explicit unavailable result, not a different
monster or a generic Spectre hit. The calc uses the reviewed effective rank, not
the character level or the bound zone's monster level.

The initial batch covers one exact action, `MASExtraAttackDistance6`, on nine
native IDs: Fettered Snake, Plague Harvester, Flathead Clubber, Fused Swordsman,
Gargantuan Wasp, Guardian Lizard, Zealous Guard, Righteous Axewielder and Starlit
Harvester. Other attacks, spells or combos for these actors remain unmodeled even
if the catalog calls them Basic Attack as well. A matching name is insufficient.

The small derived table is reproduced by `tools/export_spectre_basic_hits.py`
using hashed PoB2 v0.26.0 monster records, exact action, rank/damage tables
and hidden scaling source. It checks actor intrinsic modifiers for hit scope,
verifies the action has no direct damage override, and compares all overlapping
Plague Harvester ranks against the archived raw curve. The split between raw
weapon rolls and its multiplicative hidden scaling follows
[CalcActiveSkill.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Modules/CalcActiveSkill.lua#L1012-L1042)
and [CalcPerform.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Modules/CalcPerform.lua#L1251-L1269).
The game/server combat cadence and the user's current equipped Spectre were not verified.

### Bound Lost Men Zealot projectile reference

Two different native actors share the displayed name **Lost Men Zealot**.
The suffix `BoneCultistZealot01` owns `MPSBoneCultistZealotLightning`;
`BoneCultistZealot02` owns `MPSBoneCultistZealotFire`. Exact IDs are joined
across the pinned actor catalog, PoB's actor skill list and the underlying
RePoE stat sets. Native `BindSpectrePlayer` is the capture action; it
transforms into the exact separate `SummonSpectrePlayer` owner. The editor
uses the configured base rank of the bound group and verified minion
gem-level adjustment; it never substitutes zone or character level.

PoB's mode-3 interpolation reads the actor level computed from this
effective rank; RePoE's static projectile value is the actor-level-one
verification point, not the raw rank curve. At effective gem ranks 1, 17,
20 the actor levels are 2, 34, 40. An isolated headless reference reproduced
all six noncritical hit ranges before target mitigation:

| Effective rank | Lightning projectile | Fire projectile |
| --- | ---: | ---: |
| 1 | 4–11 | 6–9 |
| 17 | 108–327 | 187–280 |
| 20 | 158–478 | 272–408 |

The synthetic rank-20 control confirmed the wearer had +100% Spell Damage
and the minion had +0%; neither range moved. Giving the minion +100%
increased damage instead yielded **317–957** Lightning and **543–815**
Fire. The single rounding step comes after both the actor's hidden Spectre
scale and the applicable minion modifier. Monster weapon damage and attack
speed are not inputs to these primary spells.

Listed base cast time is **1.333 s**, with no listed cooldown/animation
override; this is action metadata, not AI cadence or a DPS denominator.
One reference hit from one Spectre is shown. Storms, crit-weighted
frequency, extra projectiles, and actual roster counts are not inferred.
The conservative screen across 1,565 native action IDs found five basic
spells of this shape. These two are verified; the other candidates
(`MPSExpeditionBoneCultistProjectiles`, `MPSHellscapePaleHammerhead` and
`MPSRedSkeletonCaster`) still need their own exact transformation/scale
and modifier evidence. The offline source replay is part of
`tools/project_audit.sh`; it checks 40 effective ranks for each of the two
owners and the synthetic caster/recipient controls without running Lua.
