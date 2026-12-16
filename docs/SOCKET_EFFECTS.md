# Optional native ordinary rune effects

`calc::socket_effects::apply` takes the original reviewed planned profile and
separate explicit `ConfirmedSockets` rows. It produces a new fixture with exact
typed stats and per-rune effect/provenance rows. The caller must pass the
original raw plan to each run. Passing a result back in as a base is rejected
instead of adding a second copy of the effects. It does not read or write a
worksheet, item save, gear tab state, or live game.

A caller must have explicit evidence of the item ID, its ordinary known actual
socket count and the socket state. Unrecorded and empty are distinct, and
neither produces bonuses. Supports two explicitly confirmed ordinary positions on the reviewed Sacramental Robe body armour and one per other reviewed base. This is a conservative **checked scope**, not the game's general maximum. Body armour’s ordinary two-socket allowance is cross-checked against the [augment socket reference](https://www.poe2wiki.net/wiki/Item_socket). PoB's larger `socketLimit` includes special sockets
and is not treated as actual capacity. Captured equipped items and final
defence headers, including the owned twice-corrupted Bones of Ullr,
are not projected on. A filled base fixture or unknown source contents on a
target prevent projection. Corrupted, mirrored, special, bonded, alternate and
stale item contexts are not accepted.

| Confirmed target | Supported normal effect |
|---|---|
| Planned Bone Wand | Iron/Greater Iron: +40/+50% **increased** Spell Damage. |
| Planned Bone Wand | Glacial/Greater Glacial: 14/16% of damage gained as extra Cold. |
| Planned Ancestral Tiara, Sacramental Robe or Sirenscale Gloves | Iron/Greater Iron: 16/18% local Armour, Evasion and Energy Shield increased. Applies only to defences the item has. |
| Same planned armour targets | Glacial, Desert and Storm, or their Greater versions: +14/+18 points of the exact corresponding Cold, Fire or Lightning resistance, before caps. |

These are separate typed IDs, not generic item-wide bonuses. Normal/Greater
are gated at player levels 15/30 from the pin. Bonded effects, other tiers,
idols, Soul Cores, Sceptre effects, unsupported damage types, uniques and
special capacity modifiers are intentionally out of scope. An augment whose
ordinary effect isn't checked for the target returns an error, not zero
applied damage.

The [GGG 1.0 patch notes](https://pathofexile2.com/community/post/683/comment/1569)
are patch context only. `tools/export_socket_effect_inputs.py` reproduces the
narrow subset by checking extraction and exact type/one-number/scope matches
against the native release (SQLite, file digest) and offline RePoE 1.0.0.4,
and checking the reviewed base item's native ceiling from pinned PoB2
v0.26.0. The converter reads no player records when refreshing these inputs.

Run:
```sh
python tools/export_socket_effect_inputs.py --check
cargo test --offline -p calc --lib socket_effects
```

The saved build regression verifies 0/+18/+36 uncapped Fire Resistance for zero, one and two Greater Desert Runes on the reviewed robe, single-slot projection, SQLite reopen, and clear. The worksheet can still distinguish unknown and empty entries; neither adds a stat.
