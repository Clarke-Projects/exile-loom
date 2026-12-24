# Local MCP for the native planner — read tools and owner-approved proposals

Build locally: `cargo build --offline -p demon-planner-mcp`. Configure a stdio
MCP client to launch the built executable by its absolute path. It does not
install or register a client automatically. Example for clients that accept
`mcpServers` JSON:

```json
{
  "mcpServers": {
    "demon-planner": {
      "command": "/absolute/path/to/target/debug/demon-planner-mcp",
      "args": ["--release", "/absolute/path/to/data/poe2-1.0.0.4-native-seed-v1"]
    }
  }
}
```

Omit `args` for the bundled build and calculations only. An explicit trusted
catalog release enables `catalog_lookup` after the same manifest/digest,
SQLite integrity, and baseline counts check as the native app. The startup
flag is not exposed as a tool argument. Use a project-built trusted release
directory, not untrusted files downloaded from elsewhere.

- `planned_profile`: the fixed bundled planned equipment, skills, passive allocation
  and instill. Not the current character, editable profile library, or live game.
- `planned_calculations`: one section at a time: `entangle`, `skill_damage`, `conditions`, `recovery`, `minions`,
  `requirements`, `defences`, `freeze`, `thrashing_vines`, or `thunderstorm`. The endpoint uses the same native evaluators; Magus is per hit/cast
  only. The tool does not infer a campaign penalty or gem unlocks. With a
  verified catalog, `skill_damage` uses the native action projection and reports
  scoped hit bounds, supported rate metrics, and listed base timing. An optional
  `target` object accepts entered `armour`, `fire`, `cold`, `lightning`, and
  `chaos` defences for a separate pre-critical hit preview. Unentered values
  remain unknown; baseline results and DPS are unchanged.
  For `conditions`, the result's `values.groups` remains an array of complete
  groups, with exact global effects, notes and provenance repeated for each
  page. Optional `offset` (zero-based, default 0) and `limit` (1–20, default 5)
  apply only to this section. Follow `values.group_page.next_offset` until null;
  `group_page.total` is the full group count. A response may contain fewer
  groups than requested to stay within the existing 128 KiB protocol bound.
  No group is silently omitted and no included condition row is truncated.
- `catalog_lookup`: one allowlisted module with exact literal ID/name or a
  case-insensitive name prefix of at least three characters. Max ten rows;
  exact lookups include bounded detail, prefix returns identification only.

With `--builds-db /absolute/path/to/builds-v1.sqlite` — always together with an
explicit `--release`, both startup-only and not exposed as tool arguments — the
owner-approval proposal workflow is enabled. These tools read the owner's local
build store and write only proposal documents in the inbox directory next to
that database. No tool mutates a build: applying a proposal happens only when
the owner approves it in the app (or explicitly enables trusted ordinary build auto-approval).

- `list_builds`: the owner's saved builds with their current revisions.
- `get_build`: one build — level, equipped base IDs, route summary and the
  exact workspace/route revisions `propose_build_edits` must pin.
- `validate_build`: dry-run a proposal spec against the pinned catalog, tree
  and current revisions. Writes nothing.
- `propose_build`: submit a new-build proposal (name, class, operations) to the
  owner's inbox. Annotated non-read-only.
- `propose_build_edits`: submit edit operations pinned to expected revisions.
- `get_proposal`: a proposal's status (pending, approved, rejected, applied,
  failed) and the recorded owner decision.

### Native editor parity

Read `get_build` before editing. Copy its **whole `expect` object**, including
snapshot SHA, workspace/route, worksheet and campaign revisions, metadata SHA,
and capture SHA when present. `get_build_state` provides separate pins for
read/calculation requests; do not interchange the two. New builds use native
validated operations in order; an approved candidate is committed in one SQLite
transaction. Repeated `allocate_passive` is idempotent; `refund_passive` is explicit.

| Operation | Exact fields (in addition to `op`) |
|---|---|
| `equip` | `slot`, exact `item_id`, `source`, `weapon_set` |
| `clear_equipment` | optional `slot` (omitted clears selected set), `source`, `weapon_set` |
| `equip_crafted` | `slot`, native portable `document`, `source`, `weapon_set` |
| `set_item_sockets` | `slot`, `sockets` array of `{state:empty}`, `{state:unknown}`, `{state:filled,id:<exact augment ID>}` or null, `source`, `weapon_set` |
| `set_unique_roll` | `slot`, exact `variant`, `modifier`, integer `value` or null, `source`, `weapon_set` |
| `set_snapshot_roll` | `slot`, exact `modifier`, `field` index, integer `value`, planned source, set 1 |
| `set_level` | `level` (1–100), explicit `source` for snapshots |
| `set_gem` / `set_gem_level` | `group`, `gem_id` for placement, `level`; planned source; null gem removes an ordinary draft group |
| `set_support` | `group`, `socket` (zero-based), `support_id` or null; planned source |
| `set_linked_skill` | `group`, `socket`, `gem_id` or null, `level`; planned source |
| `bind_spectre` | `monster_id` or null; ordinary draft planned source |
| `set_reservation` | `gem_id`, `count` or null, `weapon_set`; ordinary draft planned source |
| `set_captured_gem` | explicit `source:in_game`, `weapon_set`, `group`, `socket` index or null, `gem_id` or null, `displayed_level` |
| `allocate_passive` / `refund_passive` | exact `node_id` string |
| `allocate_passive_path` | `from` exact node ID, `nodes` ordered IDs |
| `set_budget` | `points` |
| `set_passive_mark` / `set_attribute` / `set_ascendancy_variant` | `node_id` plus `marked`, `attribute` (Strength/Dexterity/Intelligence/null), or `effect_id` |
| `reset_passives` | no fields |
| `set_scoped_budget` | `shared_pool`, `per_set_cap` |
| `assign_passive_scope` / `refund_scoped_passive` / `set_scoped_attribute` | `node_id`, plus `scope` (shared/set1/set2) or `attribute` when applicable |
| `equip_jewel` / `remove_jewel` | `node_id`, `jewel:{id,rarity,mods:[{id,roll}]}` on equip |
| `set_campaign_reward` | `reward_id`, `state` (unknown/unclaimed/claimed), exact `choice_id` only for claimed |
| `rename_build` / `select_build` | `name` for rename; no fields for select |
| `duplicate_build` / `archive_build` / `restore_build` | exact `state_sha` from `get_build.lifecycle_sha`, `name` for duplicate; exclusive edits |
| `import_native_backup` | native `backup` object or staged `backup_id` (exclusive new-build proposal) |

Editor source is `planned` or `in_game`; equipment/captured/reservation edits
use integer weapon set **1 or 2**, while saved read scopes use **"I" or "II"**.
Planned gems are a shared board; explicit set is not accepted for planned gem
edits. Exact native constraints apply: imported references stay read-only,
fixed snapshots cannot add/remove arbitrary groups, observed captures are notes
rather than an inferred combat model, and unverified rare/unique/Timeless effects
are not invented. Ordinary draft legacy equip defaults to planned Set I; every
snapshot equipment edit must specify its source and set. Archive/restore and
import require explicit owner review even with trusted mode enabled. Permanent
deletion remains in the native UI.

`get_native_backup` reads native backup bytes in 2048-byte UTF-8 chunks pinned
to `lifecycle_sha`; `stage_native_backup` stages ordered chunks with `offset`,
`chunk`, `complete` and returned `upload_id`. On completion use the ID in an
exclusive `import_native_backup` operation. The original source is unchanged.
Rejected chunks (including a malformed final JSON object) preserve the last
accepted upload and byte offset; retry the corrected chunk. Native backups
and both MCP transports refuse duplicate JSON object keys at every depth.
Malformed read offsets are errors, never interpreted as zero.
The server accepts no arbitrary paths, and large text stays in bounded memory
until the user reviews a proposal. See [crafting tools](MCP_CRAFTING.md) for
verified deterministic crafting and native portable recipes.

`preview_build_calculations` takes a `proposal` in `validate_build` form,
`source`, `weapon_set`, `section` and optional pagination. It replays the
proposal in a disposable native store and calculates exact before/after using
the saved-read engine. No owner record or inbox is modified.

No network, process execution, writable catalog access, arbitrary paths, or
install behavior. With `--builds-db`, the endpoint may read build metadata and
write proposal documents to the inbox beside that database; it never writes the
build database itself. Frames are capped at 16 KiB, responses at 128 KiB. An
oversized input closes that stdio session after a bounded error. Malformed
JSON, unsupported methods and excess arguments return JSON-RPC errors. No
task, resource, prompt, or subscription capability is exposed.

Protocol: official [stdio transport](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports),
[lifecycle](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle)
and [tool responses](https://modelcontextprotocol.io/specification/2025-11-25/server/tools).
This is a handshake-era server supporting 2025-11-25 and 2025-06-18, not a 2026-era
stateless server. Tests launch the real binary via pipes and drive JSON-RPC using
a small Rust test client, not a third-party desktop MCP host. Run
`cargo test --offline -p demon-planner-mcp`; add
`-- --ignored` for the separate integration test using the real local release.

## Optional packaged launcher

Promoted local releases include `releases/current/bin/demon-planner-mcp`. Give
an MCP client's stdio configuration the absolute path to this launcher as
`command`, with no arguments. It opens only that bundle's verified catalog.
The release smoke runs a real initialize/tools/list/catalog lookup of Entangle
from outside the checkout. It never configures the client or reads build history. The packaged launcher passes no `--builds-db`, so it stays catalog-only; the proposal tools appear when the owner's app runs the server, which passes `--builds-db` itself.

### Owner-granted loot-filter copy

The app starts with no authorized MCP filter target. In **Loot Filters**,
open or compose the filter you want to share, then explicitly choose
**Grant MCP copy**. This creates a separate app-managed copy. Opening a
filter alone does not grant anything. **Revoke MCP copy** removes the
grant and invalidates pending proposals tied to it.

Call `get_filter` with `{"target":"managed-filter"}` first. It returns an
`expected` pin (grant generation, revision, exact SHA-256), up to 4096 UTF-8
bytes, and up to 64 rule headers. Repeat with that pin and returned
`next_offset` / `next_rule_offset` for subsequent pages. Missing grants,
stale pins, invalid byte offsets and non-exact handles are refused.

Supply the pin to `validate_filter` and `propose_filter`. Send replacement
`text`, or up to 64 ordered `ops` applied to the pinned copy. All rule
addresses are **one-based header lines in the current intermediate document**:
`set_action`, `set_directive`, `remove_directive`, `duplicate_rule`,
`delete_rule`, and `set_continue` (Boolean `enabled`) use `rule_line`; `move_rule` uses `from_line` and `to_line`
(the moved rule lands at the destination's original position). Old zero-based
`from`/`to` are refused. Intermediate operations that insert/delete lines
change later addresses. Unknown operation fields are refused.
`insert_base_rule` takes exact catalog `base_name`, Show/Hide `action` and optional
`min_ilvl`. `set_overlay` accepts explicit 1–15 verified `base_names` selected by
the agent from the intended build, and `remove_overlay` removes only the native
marked block. These operations share the native exact-base editor; selection
is explicit, not a live build binding, and the owner reviews the exact names.
The supported condition fields and typed font, text/background/border color,
beam, minimap icons, numbered `PlayAlertSound` (1–16, volume 0–300), and
`DisableDropSound True`, `EnableDropSound`, and the two conditional drop sound
flags (`DisableDropSoundIfAlertSound` / `EnableDropSoundIfAlertSound`) use the
native filter editor. `PlayAlertSoundPositional` shares numbered alert IDs and
volume. Explicit `None` disables a numbered/positional alert; removing its
rule line leaves earlier matching behavior intact. `CustomAlertSound` and
`CustomAlertSoundOptional` accept quoted owner-supplied relative sound basenames
(separated by semicolons) and volume up to 300. Required custom overrides built-in
sound; optional custom leaves it active when the file is absent per GGG. The
editor does not read, write, copy, check or play files. Absolute/traversal/network
paths, malformed values and conflicting typed edits are refused. Existing raw
unsupported source is preserved. Actual sound output still requires game reload.
`HasExplicitMod >=N "name" ...` is a typed condition for named-mod counts.
`simulate_filter.item.explicit_mod_names` is a complete, explicitly supplied list
(up to 16 names) only with `identified:true`; unknown or partial matching remains
indeterminate. No hidden rolls are inferred. Exact BaseType checks use the
same pinned catalog as GTK. Local lint is conservative, not game validation;
syntax errors refuse submissions.

For text exceeding the transport frame limit, use `stage_filter_text` with
the same grant pin, `offset:0`, a UTF-8 chunk of at most 2048 bytes and
`complete:false`. Its returned `upload_id` and `next_offset` identify each
subsequent chunk. End with `complete:true`, then use `upload_id` instead of
`text` in validate/propose. Only one bounded upload (2 MB maximum) lives in
server memory; a newly accepted upload replaces it. An oversized rejected
append preserves the last accepted upload and offset. Revocation or changed
revision invalidates it. No chunks touch the copy or filesystem. `simulate_filter`
checks one exact catalog base and explicit item properties using the shared
native conservative order matcher; missing facts can yield indeterminate.

With saved calculations enabled, `preview_generated_filter` generates a complete
read-only draft using the native GTK wizard's typed generator and verified catalog.
Supply `profile` with `name`, optional `strictness` and `progression` (choose the
exact tool-schema labels), category policy/level/protection overrides, the five
style tiers (`protected`, `unique`, `highlight`, `build_target`, `identified_target`) and audio
settings (alert sound 1–16, volume 0–300). Optional `audio.tier_modes` selects
independent modes on those same five tiers, for example
`{"build_target":{"mode":"Optional custom","filenames":"Target.wav;Craft.mp3"},"protected":{"mode":"Positional"}}`.
Modes are Numbered (default), Positional, Required custom, Optional custom, and
Disabled. Only custom modes accept semicolon-separated relative filenames;
optional uses the numbered sound if the game cannot find the custom file.
All tiers use the selected volume. No file is read, copied or played by the
wizard or MCP generation. Optional `planned_build` requires
`build_id`, `weapon_set` (`I`, `II` or `Both`), and the exact `expected` pin from
`get_build_state` metadata; stale pins refuse generation. The result contains
paste-ready `text`, coverage, and explicit source/set scope. Identified affix-name candidates use only reviewed snapshot or checked ordinary
craft modifier IDs validated against the base pool. They are separate Show-only
rules, before the base highlights. Held modifiers are reported; roll values are
not matched. An unidentified unique-base candidate is not an exact unique or affix match. Unmapped classes
remain visible. Generation does not grant, stage, write or install a filter,
and the game reload is not claimed. Review and submit the returned text using
the existing grant/pin/proposal workflow above.

The owner sees complete replacement text in **Builds → Proposals**.
Approval checks the grant, revision and original bytes. Filter proposals
never use build auto-approval.

Approval updates only the SQLite-backed copy and keeps its prior text in
the internal receipt. To write a file yourself, use **Load MCP copy** and
**Export copy** in Loot Filters. No MCP action reads or writes your
original filter file.

### Opt-in saved workspace calculations

`--with-saved-calculations` enables `calculate_build` and `explain_stat`
only with the explicitly supplied `--release` and existing `--builds-db`.
It is opt-in for standalone stdio and incompatible with `--without-calculations`. The native server enables it when both catalog and calculations are enabled.

Pass an explicit saved `build_id`, `weapon_set` of I or II, and the exact
`calculation_expected` object returned by `get_build`. It includes the
workspace, route and campaign revisions and pinned catalog identity.
`calculate_build` returns one bounded section: attributes, resources,
defences, resistances, or spirit. `explain_stat` returns one typed row
with the native evidence scope and bounded source/limit lists. A stale
pin never returns fresh values under an old revision. The legacy workspace tools do not infer snapshots or captured values. For actual native snapshots use `get_build_state` and `calculate_saved_build` with the returned `expected` pin. The latter provides `skill_damage`, `conditions`, `attributes`, `resources`, `defences`, `resistances`, `spirit` and `requirements` where verified. `explain_saved_stat` labels native section-level evidence; `compare_saved_builds` compares exact sources/sets or two full planned builds. `get_build_state` includes equipment, skills, passive/campaign, exact approved regex and compatible support/socket/equipment/Spectre/tree choices with pagination. No missing value is substituted with zero or a bundled build.

With the same opt-in, `compare_gear` takes `from` and `to` objects
(each with `build_id` and the full `expected` calculation pins), and one
common explicit `weapon_set`. It returns bounded differences between two
saved planned workspaces, including shared equipment slots. Both sides
are read together and checked against the supplied pins before returning
differences. Archived workspaces, missing equipment records, captures,
imports, and built-in snapshots are not substituted. No build is selected
or modified, and no DPS or item-impact estimate is inferred.

`preview_passive_route` also uses the saved-read opt-in. Pass an exact
saved `build_id`, `expected` calculation pins, and a numeric
`target_node_id` as a string. It previews one shortest ordinary saved
route, rehearses the ordered allocation against the native graph and
recorded point budget, and returns at most 64 ordered node IDs. The
preview never allocates points, assigns an effect or attribute, or writes
the route. Stale pins, unknown targets, no recorded budget, capture and
weapon-scoped routes do not fall back to another graph or build.

### Optional verified catalog comparison

An operator can start the MCP binary with `--release ACTIVE_CATALOG_DIR
--patch-baseline PACKAGED_BASELINE_CATALOG_DIR` to offer the read-only
`get_patch_diff` tool. Omit `--patch-baseline` to keep the tool disabled.
A missing or invalid baseline is not replaced with another snapshot. The
request takes two exact snapshot IDs: `from_snapshot` and `to_snapshot`.
It never accepts paths from a client. The result reports changed canonical
rows and bounded examples for the exact verified pair, not a reconstruction
of full patch history. No build, filter, catalog, or updater settings change.

### Outgoing conditions
Use `calculate_saved_build` or `preview_build_calculations` with `section: "conditions"` and the selected planned weapon set. Global player and minion modifiers are separate; paginated groups expose added chance, additive increases, multiplicative more/less, explicit disabling and stun-to-pin conversion, condition duration/magnitude, armour-break coefficients, and exact intrinsic action/stat-set effects. Hits list pre-critical pre-mitigation damage types and, where the direct cold contribution is known, a weighted cold input for comparing freeze builds. This is not a percentage of the target threshold. A known minion roster count and basic action rate allow a conditional weighted cold-input rate. Conditional or unmodeled rules remain attributable, not zero. No enemy threshold, final ailment DPS, proc uptime, or simultaneous skill rotation is inferred.

Saved and proposal-preview condition reports preserve `output.groups.rows`, `total`, `offset`, and `next_offset`. The server may return fewer rows than requested to keep the exact double-encoded MCP envelope within 128 KiB, including the provenance, scenario inputs, and revision pins. Follow `next_offset` until null. A before/after preview can have different page lengths: request the smaller non-null next offset and ignore rows already seen on the other side. If one complete group plus its header cannot fit, the tool explicitly refuses instead of dropping fields or skipping groups.

Optional `condition_threshold` in the planned conditions read or preview is an explicit effective poise threshold for a non-mitigating, non-critical reference. It returns per-hit reference percentages from the same poise numerator as the UI; it does not change saves or pretend a monster's actual threshold is known. Poise scales (Freeze 2.1, Heavy Stun 0.58, Pin 4.2, Electrocute 1.7), default eligible types and single-application poison/bleed coefficients are cross-checked against the pinned PoB2 v0.26.0 [game constants](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Data/Misc.lua), [damage type rules](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Modules/Data.lua) and [offence formula](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Modules/CalcOffence.lua). Direct game evidence remains required for unmodeled source ownership, enemy modifiers, application order and sustained ailments.

Heavy stun references exclude cold damage and apply the distinct player/minion physical multiplier; a verified single melee action receives its melee multiplier. Unknown melee ownership remains a subtotal. Source: pinned PoB2 [CalcSetup](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Modules/CalcSetup.lua) and [CalcPerform](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Modules/CalcPerform.lua). Enemy-specific threshold reductions, Drenched and curse armour reduction are distinct action evidence, not assumed active.

Conditional freeze comparison: the known Drenched enemy effect is shown separately (25% more freeze buildup, not assumed active). Heart of Ice presence-based freeze threshold reduction and Vulnerability curse armour reduction are separately attributed action values; enter the effective threshold to compare freeze with or without the aura. No unconditional aura/curse uptime is assumed.


### Class-granted skills

For editable planned drafts, get_build_state (section "granted_skills") gives allocated grants separate from ordinary gem slots; section "granted_support_choices" takes the exact gem_id, socket and optional query. The verified Infernalist Hound supports set_granted_support (planned source, exact gem ID, socket, support_id or null), and set_granted_count (planned source, exact gem ID, explicit weapon_set 1/2, count or null) in the usual reviewed proposal. The allocated route is validated at replay. Counts cannot exceed the exact granted capacity. Missing active count never becomes a default; known basic DPS and Spirit links use shared calculations. Ordinary gem edits cannot edit the grant's recorded rank. Unverified linked reservation or command mechanics remain unresolved.

### Separate equipped companions (current source contract v18)

- `get_build_state`, section `companion_plans`: allocated and dormant companion plans, source-checked intrinsic attribute and resistance references, no ordinary player skill slot. Shared across the player's weapon sets. An unallocated/retired grant retains its plan but does not calculate.
- `companion_equipment_choices`: same exact companion grant and revision pin; on inventory-verified source, accepts `mainHand`, `offHand`, `helmet`, `body`, `gloves`, `boots`. Exact shield choices are included for offhand. No player equipment is changed. The optional non-empty `armour` object in `set_companion_plan` maps the four armour slot keys to exact item IDs; old saved armour stays dormant on source rollback. These are item identities only, not verified gear rolls or calculated stats.
- `companion_weapon_choices`: exact companion `gem_id`, `slot` (`mainHand` or `offHand`), optional search and page. Current source verifies non-talisman melee martial base classes; these are planned weapon identities, not confirmed equipped rolls. A longer ID prefix is never ranked ahead of an exact ID.
- `companion_skill_choices`: exact companion `gem_id`, optional query and page. Only independently verified eligible cuttable active skill gems, with natural minimum and maximum ranks.
- Use the ordinary revision-pinned, reviewed proposal operation `{"op":"set_companion_plan","source":"planned","plan":{"owner":"<exact companion gem ID>","owner_rank":20,"main":"<exact eligible item ID>","off":null,"skills":[{"gem_id":"<exact eligible active gem ID>","rank":20}]}}`. `clear_companion_plan` takes `source:"planned"` and the exact `gem_id`. No `weapon_set` on either operation. The allocated class route is rechecked in the write transaction; approval does not bypass eligibility. Old dormant records remain intact across source rollback and backup/duplicate. Owner rank is an explicit recorded rank, not an inferred character level or player gear bonus.
- Squire source: exact verified Duelist2 node 52006, separate actor level one below the player, intrinsic rank attributes and bonus per recorded socketed gem, +30 elemental resistance; unknown gear and support effects, inventory/socket capacity, full attributes, damage and action cadence remain null. The command wrapper references do not assert that a command is active. The native Overview and Skill Gems editor uses these same validation and projection paths.

These sections are only available for editable planned native drafts. A captured or imported reference is not silently treated as a planned companion.

For an eligible single weapon target, each recorded melee attack may also include a separate `weapon_base_reference`: the exact current stat-set coefficient × the target's bare base Physical range, before conversion and any rolls, actor modifiers, support effects or mitigation. Alternate components are distinct; never sum them or infer attack rate or DPS from this base-only reference. Incompatible, missing, dual-wield or otherwise unverified cases return unavailable rather than a zero hit.
