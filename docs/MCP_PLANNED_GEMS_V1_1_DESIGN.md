# Planned gem proposals: v1.1 design, not enabled

**Decision:** implement the narrow additive proposal workflow after owner/UI
review; defer wire exposure until all acceptance tests below are available.
Do not cherry-pick the old a1c51fd apply path. The current transaction and
receipt are authoritative. This design does not change MCP, saved-build
permissions, or the native manual editor.

## Proposed first slice

- Explicit operator opt-in, off by default. Existing v1 tool advertisement
  and automatic approval behavior stay unchanged. v1.1 gem proposals always
  start pending and require an explicit owner decision, including when
  v1 automatic approval is on. Fit this to the existing proposal inbox;
  do not add a direct write tool, an approve RPC, or a second workspace save.
- Existing explicitly selected ordinary build only: require numeric build
  ID, exact workspace and route revisions, non-archived/non-snapshot target
  (no personal snapshot overlays, recorded gems, active-build switching,
  build creation or cross-build edits in this slice). Pin the verified catalog
  identity as snapshot ID + module rows SHA-256 + tree rows SHA-256 from
  `catalog::verify_rule_catalog` when writing the proposal; reverify on
  approval. The v1 constant `catalog::DATASET` is not a sufficient exact pin
  for a proposal reviewed against a supported patched snapshot.
- One existing v1 bound of 64 operations, first slice gem-only. Append one
  exact cuttable main gem at the next group index with explicit base rank,
  set the rank of the exact current main gem in an explicitly indexed group,
  or append one exact support ID to an existing usable group. Never resolve
  by display name, synthesize a default rank, use a negative/out-of-range
  group, overwrite/reorder groups, or use an item/ascendancy grant as a gem.
  Require the expected main gem ID on rank/support edits. Preserve link order.
  Keep spectre binding, trigger/proxy child actions, alternate stages, skill UI
  socket expansion/removal/replacement, and operations mixed with equipment
  or route edits as separate follow-up slices.
- Offer an opt-in bounded read projection: exact eligible planned group index,
  main ID, optional recorded base rank, ordered support IDs, and usability.
  Capture this with both revisions in one coherent read. A missing rank stays
  null, not zero or a preview's level.
- Show a human-readable before/after for each canonical operation in GTK,
  including exact names/IDs/ranks and ordered links; pending and accepted notes
  are not the same as the applied receipt. No new operation is advertised until
  the owner can inspect it, approve/reject, and see the resulting revision.

## Reuse and gate placement

The editor already uses `Workspace::place_skill` (exact released cuttable
ID, duplicate and available slot/capacity checks), then
`set_planned_gem_level` (actual minimum and legal 1–20), and
`Draft::add_support` (structure, compatibility and support families).
Use those paths from one synchronous mutation helper. Require
`Workspace::skill_slots` to report Equipped for a pinned existing target.
The native loadout intentionally allows some unverified links as a draft
diagnostic; for this proposal slice, compare pre/post diagnostics for the
edited group and require the new support and any newly affected links to
be verified. Neither silently erase existing provisional links nor imply
they contribute to verified calculations.

Use the same workspace replay for dry run and apply. Approve with the current
validation and workspace/route revision checks under the existing IMMEDIATE
writer transaction. Route even this workspace-only operation through
`save_build_edit_on`; write the approved-ID receipt in that transaction.
Repair inbox JSON from the existing receipt after interruption; never
reapply a committed revision or create the appearance of an uncommitted
save. Load and save failures must not silently use empty defaults.

## Acceptance matrix

1. Baseline default schema/tool list and v1 automatic approval unchanged.
   Opt-in gem read and proposal behavior absent by default; no new filesystem
   paths, MCP write channel, or managed-filter target.
2. Actual disposable native MCP binary + GTK owner inbox: append Entangle at
   rank 5, link Heft, and show exact before/after. Validate writes nothing;
   pending changes nothing even with v1 auto-approval, explicit rejection
   changes nothing, owner approval persists all edits and one revision.
3. Reopen two same-name builds by exact IDs; only the chosen ordinary build
   changes. Compare serialized groups/ordered links to native manual edit.
   Existing captured gem sets, active build, route and passive budgets stay
   unchanged. Saved calculator reads the resulting ranks and links normally.
4. Unknown IDs, wrong current group/main identity, granted/group overflow,
   duplicate support/family, known incompatibility, new unresolved link,
   Blade Plunge below minimum, malformed rank, stale workspace/route,
   snapshot/archived target, catalog pin change and injected transaction
   failure all refuse without writing a partial workspace.
5. Existing receipt projection failure/retry ensures no duplicate write,
   including after reopen. Compile, tests, strict Clippy and native GTK
   receipt with private/disposable bundles are release gates.

The included test-only fixture checks native placement, rank, verified support,
duplicate rejection, stale write, sibling isolation and reload through the
revision-checked workspace writer. It does not claim that v1.1 or its GTK
approval UI exists.
