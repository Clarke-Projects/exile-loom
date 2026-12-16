# Native character and gem requirement checks

The pure calculation in `crates/calc/src/requirements.rs` accepts the canonical
reviewed Witch/Infernalist input. It applies the pinned class start, actual
passive attribute choices (including explicitly noted missing choices), typed
equipment mods and implicit ranges, and explicit campaign inputs. The resistance
report retains raw resistance, maximum resistance and actual resistance as
separate values; minion and Presence allies modifiers do not apply to the player.
No difficulty penalty or campaign rewards are inferred from the character level.
Unknown sockets and unmodeled contributors are listed, not converted to zero
modifiers claimed as verified game state.

The exporter checks the offline planner skill catalog's color and base
requirement weight against the pinned RePoE 1.0.0.4 extraction. Player equip
checks use the base gem row and weighted requirement rule from PoB2 v0.26.0,
not an effective level boosted by gear/supports. Magus-socketed plant spells have
independent base requirement rows under a typed parent; Heart of Ice only has
item-granted status when that equipped item is present. The Magus companion's
unlock/attribute requirements are not decided from the zero placeholder weights.
Its base requirement level is visible where pinned; missing conditions prevent a
pass. Support capacity is a separate count of linked support colors across the
fixture against one slot per five matching attributes, consistent with the
in-game sheet (e.g. 158 Intelligence → 31 capacity). This is not a support
legality validator or weapon-set-aware support capacity calculator.

An independent offline Chromium run on the original planner gave Strength 87,
Dexterity 7, Intelligence 195, all four effective resistances 75%, and the
level-20 plant row requires character level 90, 86 Strength and 86 Intelligence.
This matches native at the same inputs. Native tests also exercise L89, removing
a +5 Strength node, explicit -60 elemental penalty (not applied to Chaos),
gear maximum cap at 90, allies/minion scope, and support occupancy independently
of individual gem equip checks.

Regenerate/check with `python tools/export_requirement_inputs.py [--check]`;
test via `cargo test --offline -p calc --lib requirements`.
