# Loot filter coverage for the 1.0.0.4 native seed

This is an inventory of what Exile Loom can edit, check, and preview, not a complete list of legal Path of Exile 2 filter commands. The audited implementation is `6af71fb32d117ba17301e8b3a11275bed979a707` (see `crates/filters/src/lib.rs`, `crates/filters/src/controls.rs`, and the Desktop `filter_view`). Exact base-name lint uses `poe2-1.0.0.4-native-seed-v1`, schema 1, catalog SHA-256 `9f06d1ece1ec7e3b9b52d8dc8ea756caa0054a656259759fa9039288d6302d72`. That verified manifest pins catalog data, not filter grammar. The official Full Release filter article is referenced in [Integrations](INTEGRATIONS.md), but this checkout has no hash-pinned authoritative full filter vocabulary. No `filter-vocabulary.sqlite` is shipped by that seed.

## Rule conditions

| Coverage in this implementation | Directives |
| --- | --- |
| Typed rule editor, syntax lint, and offline visibility evaluation with supplied fields | `BaseType`, `Class`, `ItemLevel`, `Quality`, `Rarity`, `Corrupted`, `Mirrored`, `Identified` |
| Typed editor and syntax lint; visibility not evaluated | `AreaLevel` |
| Syntax lint and offline visibility evaluation with supplied fields; source editor only | `DropLevel`, `Sockets` |
| Syntax lint, source preservation; no typed edit or visibility evaluation | `GemLevel`, `StackSize`, `WaystoneTier`, `UnidentifiedItemTier`, `Width`, `Height`, `BaseArmour`, `BaseEvasion`, `BaseEnergyShield`, `TwiceCorrupted`, `AnyEnchantment`, `AlwaysShow`, `IsVaalUnique`, `HasVaalUniqueMod` |

`Show`/`Hide` are rule actions, not conditions. The editor can set either action. The evaluator handles the `Continue` marker; the typed rule editor can also set or clear it ("Continue" / "Stop here"), reflected from the selected rule, with removal byte-exact. Offline evaluation is about visibility only. A matching rule with insufficient input or unmodeled conditions may make the result indeterminate, not false. The Desktop sample form and MCP may expose different subsets of the engine's inputs. Exact `BaseType ==` names missing from the installed catalog generate warnings, not proof of game illegality. Numeric lint checks syntax; it is not an authoritative game-side range table.

## Rule effects

| Coverage in this implementation | Directives |
| --- | --- |
| Typed appearance controls and syntax lint | `SetTextColor`, `SetBackgroundColor`, `SetBorderColor`, `SetFontSize` |
| Typed appearance controls with constrained output; raw arguments are not semantically validated by lint | `MinimapIcon`, `PlayEffect` |
| Recognized and preserved; limited argument lint; source editor only | `DisableDropSound`, `EnableDropSound` |
| Recognized and preserved; no argument validation or typed editor | `PlayAlertSound`, `PlayAlertSoundPositional`, `CustomAlertSound`, `CustomAlertSoundOptional` |

Effects are not applied by the visibility evaluator. This inventory makes no claim that the Desktop previews the final appearance or audio selected by a sequence of continuing rules. Unknown directive names are retained in source and warned about; they are not recognized syntax, an assertion that the game rejects them, or evidence that the game accepts them. An unknown directive in a potentially matching rule can make visibility indeterminate. Typed or overlay edits do not authorize a general normalization of unrelated source.

## Release evidence still required

Pin a complete authoritative grammar/effect source or versioned engine-observed fixtures before promoting plausible syntax to verified game support. Cover advanced condition/effect fixtures, effective appearance across continuation, and actual in-game filter loading/reloading with known items on the target installation. See [Portal QA](LOOT_FILTER_PORTAL_QA.md) for private native file-picker coverage. A successful native desktop chooser is not a Flatpak or Proton game acceptance run: private Flatpak execution denied direct access as intended; the isolated Documents FUSE mount failed, so Open/Save/reopen inside that sandbox was not verified. Do not mark the in-game gate passed from this matrix or from a successful editor round trip.
