# Build import, patches, filters and local MCP
Companion to [architecture](ARCHITECTURE.md) and [the roadmap](ROADMAP.md). A listed integration is planned, not a claim that a provider offers a stable API.

## A. Build imports
Use a shared intermediate document: source/provider, format and schema, original hash and version, stage name and level bounds, known class/ascendancy, tree IDs and scoped allocations, inventory slots with exact items or source notes, gems/links/levels/quality, campaign, and warnings with source paths. Keep optional raw payload in the local attachment store; exported backups can omit it. Pipeline: import → parsing and limits → map to a selected dataset → inspect original vs proposed mapping → save as a new build or explicit new revision. Repeat import of the same bytes shows a duplicate warning. Never auto-merge provider state into the active build. Show imported, missing, ambiguous and unsupported fields per stage.

| Import | First supported path | Fallback/acceptance |
|---|---|---|
| Offline planner | Existing `poe2-offline-build` JSON backups; canonical build/template capture and browser export for editable profiles | No direct browser history/profile access. Preserve input patch, class, gear/rolls, gem order, tree/set allocations, campaign, submitted name, and no prior key writes |
| GGG-compatible `.build` JSON | Versioned parser for files exported by providers or downloaded by the owner | Local Raxx Cheap and two clearly archived variants; six Ghazzy stages verified JSON. Some gear slots are free-text guidance and exports omit explicit levels, links or weapon scopes. Preserve notes and unresolved identifiers; never invent exact gear, effective levels or route scopes |
| Path of Building 2 | Offline PoB2 export code/XML; bounded decoding, schema recognition and PoE1 rejection | Pin [PoB2 sources](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2), verify against at least two external fixtures, including weapons/set selection and nested supports. If a link is not supported, accept user-downloaded export |
| Mobalytics, Maxroll, PoE Vault (in that order as feasible) | User-exported file or PoB code first; optional direct published-link adapter behind source-specific capability and fixture tests | Separate adapters, permitted public endpoints only. No account scraping, browser internals, private endpoints or URL auto-fetch. Maxroll exact export still needed for a fixture; Ghazzy exact rolls not substantiated by guide text alone |
| Additional planners/hosts | Consider after the same field-coverage and schema gates | Mark unsupported link/format explicitly; never screen-scrape a speculatively mapped build |

Pin adapter version and external fixture hash. Never execute embedded scripts or open links in imported notes. Limit size/decompression/depth, reject archive escapes/external XML entities, and scope network fetch to explicit allowed provider hosts with redirect checks. Imported unknowns remain available for user review. Export our portable versioned build and reports from day one; GGG-compatible outbound format only after an in-game round trip, with documented dropped fields. Guide references: [Mobalytics Planner](https://mobalytics.gg/poe-2/planner/builds), [PoE Vault Ghazzy guide](https://www.poe-vault.com/poe2/witch/infernalist/spectre-build-guide), [Maxroll PoB tools](https://maxroll.gg/poe2/pob).

## B. All historical patch notes and current updates

**Native workflow:** Codex → Patch archive → **Pull patch notes**, then **Apply**. Pull verifies and archives the official feed without changing game data. Apply validates source identity, release and hotfix order and exact prior values, then installs an audited local snapshot and refreshes the same window. No hand-review, extra window, or restart is required. Existing builds and the packaged baseline stay untouched. A historical index gap is reported but does not invalidate a clean 1.0 pull.

The current updater recognizes nine catalog changes from launch through 1.0.0c (five rune availability changes, final Igniferis template recovery, three currency renames). It does not interpret arbitrary prose as new mechanics. Unmapped changes are archived, and newer notes mentioning these same records block application until the rules are updated. Success is for the supported catalog records, not all changes in the displayed game patch. The offline HTML planner has its own data and does not use this snapshot.
Archive all discoverable **official PoE2** patch notes, including early-access releases, hotfixes, corrections/edit history where observable, and separately labelled platform-specific changes. Do not mix PoE1 news or PTR text into live rules. Enumerate the official index by date/pagination; dedupe canonical post IDs, checkpoint observed edits and record fetch gaps rather than claiming completeness from one feed. Store original URL, publication date, retrieved timestamp, language, platform/league applicability, HTTP metadata, content digest and immutable raw archive. Ship links and generated diffs by default; review redistribution terms before bundling full note text. Default read-only offline; provide Check for updates and opt-in polling with backoff/rate limits. Same game version may have multiple revisions if content changes.

The Patch archive shows the planned differences after Pull and the actual before-and-after values read from the installed catalog after Apply. This receipt is recovered from the active data even when the patch archive has no prior notes, so a user who already applied the patch does not have to repeat it. Codex values come from the active catalog, not text substitutions that would make a merely archived patch appear applied.

The Codex’s optional Poe2DB templates are pinned and provenance-labeled reference data, separate from official patch receipts. They can identify an item and show its published modifiers; their template lines are not treated as equipped rolls by the native character calculator. The three reviewed-patch-owned templates are excluded from the fallback. The coordinated base refresh carries forward a previously verified 1.0.0c overlay without another Pull or Apply.

**Patch pipeline:** discovered → archived → candidate claims → matched typed records → independently verified → staged → approved → active. Text, including AI-assisted extraction, creates reviewable claims with location, old/new values and mechanism. Neither prose nor AI changes a live database. Compare the candidate to machine-readable sources for that patch (GGG tree/official filter vocabulary, game data through validated extraction, pinned PoB corroboration) and flag unresolved conflicts or vague fixes. Term changes map explicit IDs via reviewed aliases or tombstones. Each changed rule includes at least one positive and one regression fixture; expected changes are compared with unchanged golden cases. Model code changes are reviewed and released alongside compatible data when semantics change.

Catalog releases are immutable directories with manifest, input hashes, schema version, signatures for distributable packages, provenance and module hashes. Download into staging, reject incompatible schema/hash/signature, validate, then atomically replace an active-manifest pointer on the same filesystem. Already-open builds keep their snapshot. On update show impact on items, gems, passives, filter vocabulary and behavior; migration creates a new revision with repair list, without silently reallocating nodes or rewriting legacy gear. Preserve prior versions needed by saved builds; rollback switches the pointer, not user data. Verify recovery after process kill, disk-full and stale package. Start with [GGG 1.0 patch notes](https://pathofexile2.com/community/post/683/comment/1569), the [tree export](https://github.com/grindinggear/poe2-skilltree-export) and the [official Full Release filter information](https://pathofexile2.com/news/1420).

## C. Loot filters: full supported PoE2 language, two editor levels
**Library:** manage separate filters and revisions, reversible archive, duplicate, tagged campaign/map/strictness profiles, import/export game `.filter` and portable workspace (effects and asset manifest), diff revisions, show base NeverSink version and pinned target patch. NeverSink templates are optional local seeds with attribution. Third-party account features are not required. Compare feature coverage against [NeverSink’s PoE2 release](https://github.com/NeverSinkDev/NeverSink-Filter-for-PoE2) and FilterBlade’s author-facing experience; use [Last Epoch’s official filter UX notes](https://forum.lastepoch.com/t/last-epoch-shattered-omens-patch-notes/80571) as inspiration for understandable per-rule edits and rule diagnostics, not as syntax.

**Quick editor:** ordered cards with plain-language condition labels, enabled/disabled states, keyboard and drag reorder, duplicate/toggle, undo, search/filter, preset styles and quick show/hide/highlight toggles. Preview in-game-like label, colour, border/background, font, sound, beam and minimap glyph on example drops with a plain-text equivalent. **Advanced editor:** full valid condition/operator/action coverage for the target game patch, order, continuation, tier/range input, custom sounds, and comments/raw rule editor. Full feature parity means a per-release matrix against the game’s supported rule/effect surface plus authored workflows, not automated trade prices, hosted sync, live proprietary FilterBlade presets or promises the game itself cannot implement. Treat optional economy refresh as a separate later adapter with its own source/licensing gates.

**Parser/compiler/simulator:** lossless tokens and trivia with source spans; typed AST for known clauses and opaque raw nodes for unknowns. Unedited imports round trip byte-for-byte; edited export preserves untouched blocks/comments; validation labels unknown clauses and prevents “verified for patch” exports until resolved (offer explicitly labelled raw preservation as a separate action). Simulate ordered game rules with continuation and action-specific precedence verified against native behavior; explain matching and preempting rule, visibility and final effects on each test item. Warn about invalid BaseType on a patch, ambiguous base/unique inference, dead rules, missing custom audio assets, conflicting effects and unsafe destination paths. Do not treat unknown clauses as false or silently drop them. Export/installation writes via selected directory/portals and atomic temp-file rename with backup; detect likely Steam/Proton paths for suggestion only. Do not alter live game settings; verify successful in-game reload manually before declaring compatibility.

**Derive from a build:** translate selected gear slots, legal base IDs, requirements, candidate coverage, progression stage, item-level pools, and user strictness into a reviewable, removable build overlay on a selected filter revision. Explain every recommendation with slot and reason. Encode only conditions the game can observe; no promises about affix rolls on unidentified drops or distinct uniques on the same base unless a verified in-game condition allows it. Preview generated before/after, show what would get hidden and what still matches fallback, begin with positive highlights rather than base-hiding rules. Build changes produce a diff to review, never a silent rewrite. Regression fixtures: unidentified **Clasped Sceptre** at low ilvl gets desired cyan label, beam/minimap icon; **Bone/Siphoning Wand** rules win ahead of generic blocks; ranged rare armor still honors thresholds; Apex Cleaver wrong-patch rule is rejected; uninvolved loot is unchanged. Check against the current project Semi-Strict filter and approved NeverSink reference; broad tests plus game reload.

## D. AI interface via MCP
Optional local `demon-magus-mcp` binary over stdio (official [Rust SDK](https://github.com/modelcontextprotocol/rust-sdk)); no listener, automatic AI calls, provider keys, telemetry or network access from the server by default. Launch explicitly per client using a read-only selected workspace grants file. Give explicit build/dataset/revision IDs, structured errors, pagination and result-size caps. Scope paths to app repository data, not browsing profiles, arbitrary home paths or shell. Resource/result descriptions distinguish intended user content from external instructions; never execute imported text.

Initial tools: `list_builds`, `get_build`, `get_catalog_record`, `calculate_build`, `explain_stat`, `compare_gear`, `validate_build`, `simulate_filter`, `get_patch_diff`. Tools and desktop use the same validated engine. Proposal phase — implemented 2026-12-18 (v1, `crates/builds/src/proposals.rs` + six MCP tools): agents submit structured build edits (`propose_build`, `propose_build_edits`, dry-run `validate_build`; reads via `list_builds`, `get_build`, `get_proposal`) into a file-backed inbox next to the build store; the Builds page renders the queue inline (no popup) with operations, warnings and the agent note and requires explicit owner acceptance there. Applying is transactional through the owned revision-checked store paths (`Store::create`, `save_workspace(expected_rev)`, `save_route_at(expected_rev)`): expected revisions, the pinned dataset and the catalog release are re-checked at apply time; stale revisions, unknown items/nodes/slots, slot-incompatible items and missing planning budgets are refused with reasons, never guessed. v1 operations: `equip`, `allocate_passive`, `set_level`, `set_budget`, `clear_equipment`; gem-socket and crafting operations are deferred to their owning APIs. `calculate_build`, `compare_gear`, `simulate_filter`, `get_patch_diff` and `explain_stat` remain open. No arbitrary SQL, script runner, game-folder writes, provider crawling, release promotion or automatic commit exposed. Test that unauthorized workspaces, oversized input and stale revisions are rejected; verify stdio logs stay on stderr and read tools do not change state.

## Current tested integration paths

- Native backups, GGG-compatible local guide exports and PoB 2 XML/share-code
  import have separate handlers. The latter two produce read-only references
  and do not infer missing rolls. Identical source bytes show a duplicate notice
  without changing the active build. Older imports without a saved hash cannot
  be matched by byte identity. A canonical public Maxroll PoB 2 share URL can
  be fetched via its own explicit PoB dialog button, using the fixed anonymous
  endpoint documented by tagged PoB2. This does not support Maxroll guide URLs
  or native planner URLs. Direct Mobalytics and PoE Vault URL adapters are not
  claimed; use their publisher-exported local `.build` or PoB code.
- Codex ships a patch-note review ledger, manual official historical index
  discovery, and read-only catalog candidate inspection. Coverage gaps remain
  explicit; nothing updates the active rules from prose.
- **Patch Archive → Import local note** accepts explicit transcripts from the
  English current official PoE2 community site as well as the historical forum.
  The transcript header is `poe2-patch-note-v1`, then `Version:`, `Date-UTC:`,
  `Source:`, a blank line and the exact note body. **Fetch official post**
  also loads a numeric English patch-note post ID (1.0.0c prefilled), using
  the observed GGG frontend JSON endpoint with anonymous bounded HTTPS.
  It verifies the returned ID, staff/type/language, date and title, previews
  the plain-text note and requires explicit staging. A JavaScript shell,
  unknown response shape or fetch failure cannot enter the archive. Automatic
  discovery, current-site comment fetch and network response metadata retention
  are still open. The official 1.0.0c source is
  [GGG community post 12865](https://pathofexile2.com/en/community/post/12865).
- Independently of archive review, the runtime applies the reviewed 1.0.0c
  Spell Cascade exception to the exact Living Bomb and Untether IDs; the pin
  does not expose a distinct Ruzhan’s Brand gem ID for the same change.
  Codex clearly labels the reviewed Atsak’s Sight, Igniferis and Thunderstep
  updates and preserves the immutable prior source in Raw catalog record.
  These narrow corrections are not a full live repin or an Igniferis stat
  calculation.
- Loot Filters edits exact local rule text and offers native visual effects
  controls, conservative rule checks and exact build-target additions. Export
  writes a new file, never overwrites the game filter. Full FilterBlade parity
  is still open.
- The native **Options → MCP Server** dashboard starts, tests, stops and
  restarts the bundled localhost Streamable HTTP service. Its configurable
  endpoint is `http://127.0.0.1:8765/mcp` by default. **Clients** manages only
  the app-owned entries for supported VS Code/Cursor/OpenCode Linux JSON
  configurations; Codex and Claude Code offer their native setup commands.
  **Tools** reviews the live tool list and saves optional Calculations and
  Catalog groups. The app closes its own server on exit. Existing stdio
  clients remain supported. No WebSocket listener, LAN access, telemetry,
  personal-build access, or mutation tools are provided.

- `planned_calculations(section: "skill_damage")` reports the same protected
  planned build as GTK, including the reviewed Infernal Hound supports. The
  response separates player spells, minion actions, and Magus socketed spell
  hits; null never means zero, and no encounter DPS is inferred. This
  remains local, read-only and does not open personal workspaces.

### Ordered replay and staged 1.0 candidate

In **Codex → Patch archive**, pull official notes, review the exact evidence,
then expand **Apply reviewed 1.0 changes** and choose **Build reviewed 1.0.0c candidate**.
Inspect the resulting directory with **Codex → Catalog audit**. It is isolated
from the active app dataset and saved builds. It is not a new game pin or a
complete historical snapshot, and it does not change the offline HTML planner.

The replay checks an explicit list of version + numbered hotfix + official URL,
verified note hashes, predecessor order, and exact before-values. Rebuilding
is deterministic; the staged artifact records the digest and source trail.
Removed IDs remain tombstones. Only an explicit restoration referring to the
removing patch can revive one; an old update or add cannot. Source publication
timestamps are not a substitute for verified rollout order.

The built-in recipe uses the pinned catalog and reviewed launch facts for its matched records:
- [1.0 launch](https://pathofexile2.com/en/community/post/683): prevent new acquisition of the four Vision Rune IDs and disable Legacy of Kingsguard for new use, without deleting their existing item records.
- [1.0.0 Hotfix 5](https://pathofexile2.com/en/community/post/2941): apply the temporary Igniferis recovery result to the replay.
- [1.0.0b](https://pathofexile2.com/en/community/post/8442): verified checkpoint; this recipe does not model its fixes.
- [1.0.0c](https://pathofexile2.com/en/community/post/12865): replace that temporary Igniferis value, and rename three exact Reforging currency IDs. The new artwork is unresolved, so the candidate does not present the old icons as the new ones. Other same-name quest IDs are not changed without an exact mapping.

Unit tests exercise reverse arrival order, missing/altered evidence, stale
before-values, explicit removal/restoration, and the final rows in a copied
SQLite catalog. Unknown mechanics and later hotfixes are not silently applied.

For the optional Linux patch publish ENOSPC acceptance gate, run
`tools/qa/native_patch_enospc.sh COMPILED_DESKTOP_TEST_BINARY NEW_EVIDENCE_DIRECTORY`.
It runs the existing native patch update fixture under private Wayland and
injects an ENOSPC result only at the exact isolated v3 publication rename.
It does not fill a filesystem, ship a runtime fault hook, or alter existing
saves. After the fault it verifies no published successor or abandoned staging
directory and retries without injection. The scratch activated catalog in the
evidence directory is QA material, not a distributable game data pack.

Per-build historical rule pinning is a [separate proposed migration](PATCH_RULE_PINS.md).
Portable schemas 1–7 do not record a unique exact patch snapshot; retaining
their records across a process restart does not preserve old formulas.
