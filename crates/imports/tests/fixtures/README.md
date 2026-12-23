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