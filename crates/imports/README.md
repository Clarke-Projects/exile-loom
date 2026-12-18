# GGG guide export imports

`parse_ggg(bytes, resolver)` reads a local, UTF-8 GGG guide export. It does not retrieve the source URL, unpack online site-specific encodings, launch a browser, validate gear for crafting, or calculate a build. Export notes and URLs are untrusted plain text. A consumer should never execute markup or automatically open a URL.

The Raxx exports use objects for their support links; the PoE Vault endgame export uses raw support IDs. Both are supported, in documented order, with duplicate link occurrences preserved. Character level intervals are stored separately and never used as gem or item levels. Gear notes are preserved exactly, including display markup, unique names, slot IDs and coordinates, but no item rolls, sockets or implicit stats are inferred. Absent lists remain absent; explicit empty lists remain empty.

`Resolver` maps exact published IDs into the app's pinned data. Supply empty candidates if unknown, one candidate if verified, or multiple candidates if ambiguous. Do not select a candidate by first match or convert a numeric-looking ID without catalog verification. Unknown ascendancy display names remain unresolved, with their original ID retained. The currently verified aliases are Druid1 (Oracle) and Witch1 (Infernalist).

`ReferenceBuild::to_json()` returns schema 1 with format `ggg-guide-build`. Equipment, skills and passives are arrays, or null if omitted. A gem has `source_id`, nullable `catalog_id`, `resolution`, `candidate_ids`, `level_interval` and `additional_text`; active gems add `supports`. Passives use nullable numeric `node_id` instead. An exact match never loses whether it came from an archived export. Warnings and unresolved counts are provided for display. Do not insert this shape into the native calculator's build input.

Limits: 2 MiB input, bounded text and arrays, JSON recursion limit, duplicate-key rejection at every level, and strict types for parsed fields. A malformed field returns its path when available. Unknown JSON fields are ignored.

Tests include short public excerpts from Raxx's Cheap Plant Oracle and the PoE Vault Infernalist endgame exports; only the records needed to exercise real input formats are bundled. Full-file manual smoke testing with the locally available exports covered all three Raxx endgame variants and six PoE Vault stage exports.

## Path of Building 2 reference imports

Use `parse_pob(bytes, resolver)` for a pasted local export code or local UTF-8 XML. This accepts the PoE 2 root only; no URLs, link following, network, or direct calculator inputs. The XML is interpreted against the tagged v0.26.0 [share-code exporter](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Classes/ImportTab.lua), [build serializer](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Modules/Build.lua), [items](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Classes/ItemsTab.lua), [skills](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Classes/SkillsTab.lua), [tree spec sets](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Classes/TreeTab.lua), and [passive IDs](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Classes/PassiveSpec.lua).

The output `PobBuild::to_json()` shape has schema 1 and format `pob2`:

- `class`, `ascendancy`, `level` and `target_version` come from explicit Build attributes. Level is PoB's planning level, not verified character state. A name is not invented where PoB did not export one.
- `equipment` contains raw item text, PoB-local item IDs, exact variant and modifier range selectors, slot references and item sets. These are not database IDs or legal affix rolls. A stored range selector is not a displayed affix value.
- `skills` preserves sets, groups, exact game and granted-effect identifiers, gem-level/quality/count fields, notes and enable state. It does not infer a support gem merely from position. The trusted resolver may disambiguate by checking both gem categories against their exact source IDs.
- `passives` preserves spec order and active index, per-spec tree version, raw numeric node IDs, weapon-set allocation lists, jewel item references and node notes. Native IDs are only populated where the trusted resolver confirms the exact numeric ID. Matching a numeric ID alone does not prove cross-version stat or allocation parity. A legacy URL is only marked present, never fetched or converted.
- Notes are inert strings. PoB's computed PlayerStat and Calcs outputs, links, and unsupported overrides are not used in calculations.

Encoded input is limited to 2 MiB; raw and inflated XML are limited to 4 MiB. The parser bounds XML depth, event count, attributes, and text; requires a single well-formed document with no duplicate section/attribute definitions where ambiguity matters; and rejects DTDs, custom entities, processing instructions, mixed compression members, and truncated or trailing compressed bytes. The predefined XML entities and numeric character references are decoded as text only.

Offline tests include a synthetic code/XML fixture transcribed from the documented v0.26.0 schema, not a supplied player build. They verify the same output through local raw XML and padded/unpadded URL-safe zlib codes, exact reference retention, and rejected malformed/oversized inputs.

### Optional public Maxroll PoB 2 share URL

The GTK PoB import dialog accepts a separate explicit **Fetch Maxroll link**
action for canonical `https://maxroll.gg/poe2/pob/{id}` share URLs only.
[Pinned PoB2 v0.26.0 BuildSiteTools.lua](https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Modules/BuildSiteTools.lua#L35)
documents the fixed public download route. The fetch is anonymous, read-only,
does not follow redirects or use saved cookies or credentials, and runs off the
UI thread. The response must be HTTP 200 plain text, at most 2 MiB, and pass the
same strict PoB code parser as a local import. The saved reference records its
canonical source URL without changing the active build. Equal source bytes
leave any existing reference untouched. Closing the dialog prevents import;
the bounded request can finish independently. Offline imports and app startup
never need the network. Maxroll guide URLs and native planner formats are not
covered by this adapter.
