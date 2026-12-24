# PoB export fixtures — provenance

**These fixtures are SYNTHETIC. They are not captured real PoB builds.**

They were constructed by Hermes (2026-12-23) from the tagged PoB 2 v0.26.0
serializer field names that `crates/imports/src/pob.rs` accepts and rejects.
No real player data, no fabricated provider facts: every element and
attribute below is a format-level construct, and the reference JSON the tests
assert is produced by the parser itself from these bytes.

They live on disk (rather than as inline strings) so the accepted import
format is reviewable and SHA-256-pinnable. If a fixture must change, the hash
below must be updated in the same commit.

| Fixture | SHA-256 |
|---|---|
| `pob-export-synthetic-full-v0.26.0.xml` | `dc61c54cb9f8779e5425782b394d81f048a30f63f7d584244090f531865bedd3` |
| `pob-export-synthetic-legacy-spec-v0.26.0.xml` | `6ce3716122e43e72dbbdd025a7a262ea9a66c33969f07eff30e66456e004fad4` |

Coverage of `pob-export-synthetic-full-v0.26.0.xml` (exercised by
`tests/pob_fixtures.rs`): Build title/class/ascendancy/level/targetVersion;
PlayerStat inertness; item variants + `nil` attributes; ModRange raw values;
multi-line item notes with entities; ItemSets (title, weaponSet, slots,
rune slots); legacy root-level Slot; SkillSets with weapon-set flags; exact /
ambiguous / unresolved gem resolution; `nil` gem levels; Tree with two Specs
(`nodes=""` explicit-empty vs resolved list); resolver-mismatch nodes staying
null; weapon-set node lists; sockets; notes via attribute and via decoded
element text; variant overrides; CDATA root notes; document comments skipped;
inert Import link.

Coverage of `pob-export-synthetic-legacy-spec-v0.26.0.xml`: root-level `<Spec>`
legacy layout without a `<Tree>` section; `has_legacy_url` with explicit nodes
present (warning must not fire); the legacy URL never leaving the document;
absent sections staying null (no invented tree or active spec).

## GGG Build Planner fixture — OFFICIAL, not synthetic

`ggg-official-titan-warrior-v1.build` is the OFFICIAL "Titan Warrior" example
from the GGG developer docs (Build Planner file format, "Version 1
(Experimental)"; pathofexile.com/developer/docs/game#buildplanner), taken from
the owner-provided docs printout (updated 18/12/2026; source pinned at
`coordination/next-workstreams-20261224/ggg-devdocs-integration/PLAN_SOURCE_game-docs.odt`,
SHA-256 `c926bb62f22b058af54c21cce763bc5ed8fd1b4877768334e97545a7107e339d`)
and extracted programmatically from `content.xml` — NOT synthetic, no player
data. SHA-256 `fa8bb4eb1be8d996ec6b211965cc5fb9734783273e552e8dd82509f1d13d59e0`.
Exercised by `tests/ggg_bridge.rs`: official-shape parse (34 passives = 25
bare ids + 9 objects, 4 skills, 8 supports, 9 inventory slots), seed-backed
id resolution, and the parse→export→parse round-trip. The test's 34-entry
PassiveSkills-id→node-hash map was extracted from the pinned seed
`tree-graph.sqlite` (poe2-1.0.0.4-native-seed-v1) on 2026-12-24 — update it
only by re-extraction from the pinned seed, never by hand.