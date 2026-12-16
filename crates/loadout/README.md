# Native loadout draft core

Immutable drafts accept exact pinned catalog identifiers. Mutators create a
validated new value or return an error without altering the input. No I/O,
renderer, affix generation, stat calculation, or active build persistence
lives here.

```json
{"schema":1,"gear":{"body":"unique:0"},"skills":[{"gem":"Metadata/Items/Gem/SkillGemUnearth","supports":[]}]}
```

The example shows the current release's exact catalog identifiers. Store the
catalog release identifier **alongside** this document: ordinal unique keys
such as `unique:0` identify entries within that pinned release, not all future
catalog builds. Do not silently migrate those identifiers across releases.
Gear/skill names, attributes, levels, rolls, stats, and affixes are not
stored or inferred. `Draft::from_json` revalidates the full draft against the
same resolver, rejecting unsupported fields/slots and invalid references.

## Resolver boundary

- `gear` returns the exact requested catalog ID plus `GearClass` and
  `ItemKind`. Use the pinned equipment base category; for uniques require
  an unambiguous exact underlying released base (e.g. `currentTemplate.base`
  with one exact source match). Generic unique categories (e.g. “Mace”),
  search result labels and English display-name guesses are not enough.
- `gem` resolves a selectable exact ID into Skill or Support. Do not accept
  unreleased or unresolved search placeholders.
- `compatibility` must only return Verified or Incompatible when backed by
  actual rule evidence. The fallback is Unverified. Such links are draft
  selections with explicit `validate` diagnostics, not assertions of
  legality or input for verified calculations. Incompatible links fail
  validation. Exact repeated IDs within one group are rejected; there is
  no guessed support-family/tier or global support-duplication rule.
- The initial offhand scope supports shields, foci and sceptres; it does not
  try to simulate quiver exceptions, dual wield, swap sets, special
  passives or double sceptres. A two-handed main hand is incompatible with
  every supported offhand. Equipping one does not automatically erase the
  previous offhand; the user must clear that slot.
- Up to 16 planned skill groups and five links per group are application
  limits, not claims about game unlocks. Changing the active skill in a
  group clears its old links; reselecting the same ID keeps its links.
