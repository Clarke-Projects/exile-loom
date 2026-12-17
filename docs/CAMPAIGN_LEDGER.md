# Native campaign reward ledger

`calc::campaign` is a pure, offline calculation over a selected character's
explicit evidence. It does not read or write files, infer story progress from
level, identify reward claims from the portrait glyphs, or reconstruct a claim
from Spirit totals. A missing record and an explicit `unknown` both produce
an unknown row. Explicit `unclaimed` is separately visible. No reward from
either state contributes to totals.

The neutral JSON exchange format uses an opaque character identifier chosen by
the storage/UI layer:

```json
{
  "schema": 1,
  "ruleset": "1.0.0.4",
  "character_id": "character-a",
  "claims": [
    {"reward_id": "beira", "state": "unclaimed"},
    {"reward_id": "tawhoa", "state": "claimed", "choice_id": "dex"}
  ]
}
```

The example is not Mathias's profile. An array lets the validator reject
duplicate reward entries rather than silently choose one. Mutually exclusive
reward options occupy one record; changing the choice replaces it. Parse checks
the explicit expected character ID, ruleset, field shapes and a 16 KiB limit.
The caller owns atomic save and character selection. Importing the old offline
planner's schema-1 data applies its explicit `choices` only; unrelated portrait
`markers` and inferred Spirit are not claim evidence.

## Verified scope and provenance

- `assets/preview/campaign-inputs.json` is reproducibly extracted from the
  original 1.0 offline planner's declared definitions, not its browser save.
  It records the source SHA and per-option source link. Display labels such as
  "Thrax’s Book" are checklist names for the boss/quest, not a claim about a
  unique inventory item name. The twelve ordinary campaign point rewards
  yield two points each; the separately tracked Olroth reward yields one.
  Spirit, attributes and resistances are emitted as raw addends, not totals
  copied from a screenshot. The three Spirit skulls contribute up to 100,
  with a separately confirmed +10 from Uhtred's boon only if recorded.
- [Official 1.0 campaign bonus system](https://pathofexile2.com/community/post/2895);
  [extracted in-game quest item and option text](https://poe2db.tw/us/Quest_Items);
  [extracted quest names/objectives](https://poe2db.tw/us/Quest);
  [extracted game glossary for weapon-set points](https://poe2db.tw/us/Weapon_Set_Passive_Skill_Points).
  The glossary applies weapon-set points to the default tree as well. The
  [pinned PoB2 allocation implementation](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Modules/Build.lua#L970-L1029)
  uses a single ordinary pool plus a weapon-set allocation limit; do not add
  the two display numbers together. That implementation supports the budget
  mechanics, not the current quest list: its separate quest table still has
  old Interlude rows and calls Blind Beast a point source. The offline 1.0
  catalogue uses its Sulphite Potion resistance and the Dark Mists tome as
  distinct rows, consistent with the named quest-item tooltips. No Cruel or
  old Qimah choice is added.
- An example L100 with all twelve +2 point rewards and the explicit Olroth +1
  gives 99 from level, 124 tracked shared points and a limit of 25 applicable
  to each set. This is a calculation over those claims, not a universal game
  ceiling; the ledger does not assume other sources, class mechanics, special
  point modifiers, ascendancy points, Atlas points, or actual route spending.
  Unknown-point potential covers only this pinned ledger.
- Other existing 1.0 choices (charms, flask bonuses, maximum Life/Mana,
  defensive lessons) remain available for recording with known text, but
  this module does not apply them to the currently validated outputs. Native
  sheet/recovery calculators are not altered by this module alone. To wire
  them later, pass the additive attributes/resistances and Spirit to those
  calculations exactly once; campaign resistances are not a difficulty
  penalty.

Verify: `node tools/export_campaign_inputs.mjs --check`;
`cargo test --offline -p calc --lib campaign`.

## 1.0 choice and item audit

- **Clan Relics** has one active option. The two exact keys are still
  clans/kabala and clans/sun; each grants one charm slot. Kabala adds
  30% increased charges gained, Sun adds 30% increased effect duration.
  [Game-data entry](https://poe2db.tw/us/Clan_Relics).
- **Venom Draught** is a single choice group: Stone, Veil, or Clarity.
  The neutral socket title describes the group rather than treating the
  last option as the whole reward.
- **Mysterious Vial** is the fixed Act 5 reward under Gemcrust Skull:
  5% increased maximum Life. Its primary game flag
  QuestFlagRewardPassiveWaterWheelVial-TitansHeadUsed also links the legacy
  Molten One's Gift, so do not import two claims for the same benefit.
  [Game-data entry](https://poe2db.tw/us/Mysterious_Vial).
- Yama's Silver Coin leads to claiming the Tattoo from Navali in the
  Trial of the Ancestors; the coin and tattoo are not two independent
  passive-point rewards. [Quest objectives](https://poe2db.tw/us/Trial_of_the_Ancestors).
- Native numeric inputs distinguish flat Life, increased Life/Mana, and
  increased Mana regeneration. Unsupported exact effect fields are kept
  as record-only data and are not passed off as calculated values.
- The current extracted passive tree places Sisters of Garukhan (49308)
  between Clan Relics and Venom Draught at the former question-mark socket.
  This changes the displayed identity only, not saved claims or passive points.
  Existing raw manual associations remain available in saved data.
  [Extracted game tree](https://repoe-fork.github.io/poe2/passive_skill_trees/Default.min.json).


## Editing from the passive hub

The sixteen locations are fixed. Clicking a ring icon opens that reward only;
the separate **Reward sockets** command is a keyboard-accessible browser, not
a way to reassign positions. Each multi-choice reward has one radio group:
Clan Relics, Venom Draught, Goddess of Justice, Rakiata’s Lesson and the three
tattoos. Choosing or closing the dialog does not save; **Save reward choice**
replaces the previous choice for that reward.

Overview, Passive Tree and the Campaign rewards tab share the same per-build
ledger, including a separate local ledger for the bundled Demon Magus plan.
The bundled source, saved route and in-game character are not edited. Imported
guides and archived builds remain read-only.
