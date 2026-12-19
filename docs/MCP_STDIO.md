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
- `planned_calculations`: one section at a time: `entangle`, `skill_damage`, `recovery`, `minions`,
  `requirements`, `defences`, `freeze`, `thrashing_vines`, or `thunderstorm`. The endpoint uses the same native evaluators; Magus is per hit/cast
  only. The tool does not infer a campaign penalty or gem unlocks. With a
  verified catalog, `skill_damage` uses the native action projection and reports
  scoped hit bounds, supported rate metrics, and listed base timing. An optional
  `target` object accepts entered `armour`, `fire`, `cold`, `lightning`, and
  `chaos` defences for a separate pre-critical hit preview. Unentered values
  remain unknown; baseline results and DPS are unchanged.
- `catalog_lookup`: one allowlisted module with exact literal ID/name or a
  case-insensitive name prefix of at least three characters. Max ten rows;
  exact lookups include bounded detail, prefix returns identification only.

With `--builds-db /absolute/path/to/builds-v1.sqlite` — always together with an
explicit `--release`, both startup-only and not exposed as tool arguments — the
owner-approval proposal workflow is enabled. These tools read the owner's local
build store and write only proposal documents in the inbox directory next to
that database. No tool mutates a build: applying a proposal happens only when
the owner approves it in the app.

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

Operations v1: `equip`, `allocate_passive`, `set_level`, `set_budget`,
`clear_equipment`. Unknown items, nodes or slots, stale revisions, dataset or
release changes and missing planning budgets are refused with reasons. Gem and
crafting operations are not part of v1.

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

Use the exact `target: "managed-filter"` with `validate_filter` and
`propose_filter`. Filesystem paths are not accepted. Send complete
replacement `text`, or a bounded ordered `ops` list to run against the
current managed copy. If you also send base `text` with ops, it must match
the copy exactly. The owner can inspect the complete replacement in
**Builds → Proposals**. Approval checks that the original grant and revision
still match. Filter proposals never use build auto-approval.

Approval updates only the SQLite-backed copy and keeps its prior text in
the internal receipt. To write a file yourself, use **Load MCP copy** and
**Export copy** in Loot Filters. No MCP action reads or writes your
original filter file.

### Opt-in saved workspace calculations

`--with-saved-calculations` enables `calculate_build` and `explain_stat`
only with the explicitly supplied `--release` and existing `--builds-db`.
It is off by default and incompatible with `--without-calculations`. No
launcher behavior or approval settings change.

Pass an explicit saved `build_id`, `weapon_set` of I or II, and the exact
`calculation_expected` object returned by `get_build`. It includes the
workspace, route and campaign revisions and pinned catalog identity.
`calculate_build` returns one bounded section: attributes, resources,
defences, resistances, or spirit. `explain_stat` returns one typed row
with the native evidence scope and bounded source/limit lists. A stale
pin never returns fresh values under an old revision. Native snapshots,
references, unknown values and whole-build DPS are not inferred.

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
