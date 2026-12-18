# Catalog schema, source pins and acceptance
Companion to [architecture](ARCHITECTURE.md). These are proposed contracts for the Rust migration, not an implemented schema.

## Independent modules, consistent releases
Each row has a typed ID and points to an origin record (source, revision, locator, hash). Game IDs are strings or native integers in a type namespace; translated display names are never primary keys. Cross-file foreign keys are checked by the release verifier for the exact snapshot and namespace. One release may contain several input versions, recorded explicitly; all readers must use the same selected released manifest.

| Read-only file/module | Primary entities and invariants |
|---|---|
| `base-items.sqlite` | bases, classes, native tags, requirements, implicit stats, slot/socket rules, art locator |
| `uniques.sqlite` | unique IDs, base references, implicit/explicit records, current/legacy variant and roll ranges; never merge conflicting variant rows |
| `prefixes.sqlite` and `suffixes.sqlite` | separate native generation domains; combined Affixes search view; typed families, tier, ranges, weight, exclusive mod groups and effect IDs. Crafted, implicit, enchant and other special mods go in `special-mods.sqlite`, not fake prefixes |
| `item-pools.sqlite` | item base → pool → mod and generation with item-level, eligibility, drop/craft and availability flags; negative and historical rules are first-class |
| `skill-gems.sqlite` and `support-gems.sqlite` | skill definition, levels, quality, gem/additional requirements, required tags/conditions, support categories and restrictions; granted, Spirit and proxy skills retain typed origins; keep minion templates and action data in `minions.sqlite` |
| `tree-graph.sqlite` | canonical topology, node IDs, coords, groups, edges and overrides |
| `layouts-*/passives/{attributes,small,notables,keystones,special}.sqlite` | derived presentation partitions from the canonical graph, not separate legal-allocation or stat sources. Preserve generic option identity and raw source traits, classify by traits rather than drawn size, and never duplicate edges |
| `classes/<class-id>.sqlite` | one per exported class; base attributes, start, ascendancy availability/nodes, per-class overrides and catalog revision. Do not copy graph; only playable classes are selectable for that patch |
| `rewards.sqlite`, `augments.sqlite`, `filter-vocabulary.sqlite` | separate campaign choice groups, socketables/effects with slot applicability, and versioned filter grammar/vocabulary; filenames are release outputs, not UI-facing inputs |
| `provenance.sqlite` | field-level source links, record history/aliases/tombstones, verified patch claims and unresolved discrepancies |

Use exact range endpoints, signed stats and units, not only formatted tooltips. Store references with explicit domain (for example `prefix:<id>`) and optional variant; catalogue-level mods never overwrite the owner’s observed item. Keep separate imported/observed/estimated/unmodeled states. Known battle effects that lack parser support are visible and omitted from totals with diagnostics; never silently approximate. No magical “+minion and +spell levels each on one amulet” combination: an actual pool/group fixture must decide legality.

## Checked local anchors on 2026-12-16
Pinned seed inputs, relative to the project root (not remote URLs):

| Local input | Verified result |
|---|---|
| `My build/poe2-data/poe2.sqlite` | 24,714 catalog entries, 2,114 base-pool rows, 102,627 pool-mod rows; SHA-256 `9f06d1ece1ec7e3b9b52d8dc8ea756caa0054a656259759fa9039288d6302d72` |
| `Linux app/sources/official-tree.json.gz` | Raw export 5,593 nodes, 12 entries for class data, 2,046 groups; decompressed SHA-256 `765bcfa6f95d7361d8f0dbd820a38b32fe0a02ecf616bfbac75eba4b8e0f5966`; [GGG export revision](https://github.com/grindinggear/poe2-skilltree-export/tree/73854d1d3484e99dac5a4f82f3b6e0ab9ee45c18) |
| `My build/passive-tree/class-graphs.json` | Class-projection reference, not the whole raw graph; SHA-256 `002a2da046cdc9749d5f21d1d564dbd2c4dabf8921983d708cdfa5a5d82903ce` |
| `My build/skill-editor/skill-damage.json` | SHA-256 `aa57078515c0f381eef565a43f7aa1111b9a1eb930fe60340f6be672eaa4ba6a` |
| `My build/skill-editor/minion-data.json` | SHA-256 `8989366418c91a162fa66452b9672519e6e452459f5a6e8ad50b082503f6b6ab` |

The web planner catalog is a **locally built artifact**, not an upstream SQLite download. Bootstrap from a verified local copy; reproducing the seed later starts from its manifest’s pinned raw RePoE inputs, PoB2 v0.26.0 records and recorded normalization/exclusions. Do not fetch a mutable URL and call it a pin. Count raw and projected rows independently: raw tree 5,593 is not expected to equal the offline app's current projection (4,995 nodes); likewise distinguish 12 exported class entries from ten playable in the current library and Codex unique rows from equippable current templates.

## ETL acceptance
`xtask fetch` (opt-in) → `normalize` → `build-data` → `verify` → `diff` → explicit `promote`. Sort by stable IDs; verify source hashes, schema/version, SQLite integrity and cross-module references. Run count and distribution checks (kind and availability); field and alias checks; illegal/valid item fixture pairs; class route reachability and no class overrides bleeding across builds; expected changes and regression-safe unaffected rows. Replay semantic content digests from canonical rows, not platform-dependent SQLite byte output. Produce a machine-readable release report with complete/pass, partial, blocked and unsupported records. Keep previous valid dataset installed and continue to load pinned builds against it.

## Derived class and passive layout databases

From the same checksum-verified GGG passive-tree release, `cargo xtask
stage-layouts data/layouts-73854d1d-v1` writes 12 separate class metadata
databases and five passive presentation layers: attributes, small, notables,
keystones, and special (including class roots, ascendancies, sockets and
masteries). The five layers contain each positioned node once. They are
presentation partitions, not independent sources of stats or legal allocation.
Edges and native allocation continue to use the canonical verified graph.
In the pinned seed, there are 1,325 rows with `kind = notable` but 1,326 raw
`isNotable` flags. Crystalline Phylactery (node 17788) is a socket with its
raw notable trait preserved. It is not a second node or a missing notable.

`cargo xtask verify-layouts data/layouts-73854d1d-v1` validates file integrity,
then compares the class identities, paired starts, positions, artwork paths and
every node body against the canonical graph; changing the manifest digest
alone does not pass. Codex Class layouts shows the same metadata without
requiring the derived databases. It does not substitute other class portraits
for missing runtime assets or imply that a placeholder is playable.

## Native parity coverage check (EL-05)

Run `python3 tools/catalog_coverage.py` from the native project. It checks the source
and module hashes, compares full rows for the nine projected content domains,
compares pool multiplicities, and checks tree IDs against the pinned source.
Use `--seed` and `--art` to audit a packaged bundle rather than the checkout.
It emits JSON for the release evidence and exits nonzero on projection drift.
The Rust catalog/layout gates additionally check graph records, topology and
layout semantics; ID equality alone does not replace those checks.

The 1.0.0.4 native seed copies 24,714 content rows, 2,114 base-to-pool links and
102,627 pool-mod rows with no missing/extra records. All 5,593 tree nodes, 2,046
groups and 12 class identities match the pin. This is projection coverage, not
evidence that the seed includes every mechanic or latest patch. Before filling
a gap, check whether the missing information is in the source, excluded from
the projection, or unsupported by the application.

Three unique records have no bound native art in this snapshot: Zalatl’s Ire,
Gatecrasher and Silver Wolves Heirloom. Keep them explicitly unillustrated
until an exact asset is verified. Complete patch-aware lifecycle, mechanics
coverage and field-level provenance remain separate from seed equality.

### Offline installed artwork proof

Run `python3 tools/codex_art_coverage.py <bundle>` (Pillow required).
The audit opens only the packaged seed and local artwork. It checks every
row's binding path and exact source against the bundled manifest, hashes
the bytes before decoding, and reports original dimensions relative to
the UI slot at each backing scale. Image dimensions smaller than a slot
are not a corruption finding; the Codex intentionally avoids enlarging
them beyond their original backing pixels. Unused manifest assets and
malformed, unsupported, or mismatched bindings fail the audit.

The 39bc0bf archive matches 5,706 bound records to 3,579 decoded exact
manifest assets. Only three unique images are absent: unique:493 Zalatl’s
Ire (FourUniqueTalisman15_), unique:504 Gatecrasher (FourUniqueCrossbow3),
and unique:511 Silver Wolves Heirloom (FourUniqueOneHandSword16). Their
pinned visual identifiers are known, but their artwork bytes were absent
from the verified packaged manifest and sibling archived cache. This is
not proof that no image exists upstream. The artifacts for Requiem
(unique:459) resolve to an exact 212×316 original, but neither Requiem nor
Silver Wolves Heirloom has a verified gameplay sword subtype beyond the
broad Sword class in the current pin. The two missing-art but otherwise
known Talismans and Crossbows remain in their exact type filters.

The hash audit proves consistency of this package, not redistribution
rights, an independent live patch cache, or completeness of the live game
database. No artwork was downloaded, replaced or authorized for sharing.

The native GTK fixture verifies that the Lesser Life Flask list and detail
widgets hold the same exact 105×212 texture. It then snapshots their real
GSK geometry. In a virtual KWin Wayland session, the 150 logical-pixel
detail slot draws approximately 74.292×150 at 1× and 52.5×106 at 2×; at
the latter scale it draws exactly 105×212 backing pixels. The odd
dimension used to center at x=97.5 backing pixels at 2×; it now starts
at x=98 without enlarging or cropping the image. A virtual 1.5× output
also passed the GTK backing-scale check (GTK reports 2); compositor
presentation resampling is outside this test.
