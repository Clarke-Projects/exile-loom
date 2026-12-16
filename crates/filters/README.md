# Lossless PoE2 filter text and bounded lint

Input: UTF-8 only. `Document::parse` indexes ordinary Show / Hide blocks, their
directives and optional Continue, and retains the original byte sequence.
`as_text` is the export source; do not reconstruct from tokens. Comments,
indentation, BOM, CRLF, and an absent final newline remain intact. No I/O,
debouncing, filesystem installation, or editing of the game config is done here.

The supported lint highlights structural/quotation errors, common scalar
conditions and basic colors. A caller supplies exact names from the installed
catalog. Only explicit `BaseType ==` is checked for **exact** name membership.
Implicit/partial names cannot be proven invalid using an exact-name lookup.
An absent name is a warning rather than a game error: the local catalog may
lag the filter or omit non-equipment bases. An unknown directive remains intact
and gets a warning rather than being considered valid. Built-in audio/visual
styles are recognized, not fully validated or simulated.

`evaluate` only models ordinary ordered actions: matching non-Continue stops
evaluation; a matching Continue defers while retaining the last matching
visibility. The caller supplies match/nonmatch/unknown for conditions. A
potentially matching unsupported statement returns Indeterminate. Imports
are never read, and a document containing an import or unsupported block
header cannot be predicted. NoMatch avoids claiming a game-default action.
This is not a game importer or a FilterBlade replacement.

Language reference: [GGG Item Filter reference](https://www.pathofexile.com/item-filter/about).
For the user's full local read-only fixture, set `POE2_FILTER_QA` to the path of
`Demon Magus - Semi-Strict.filter` and run the test suite. No original copy is
vendored or rewritten.

For exact-name QA against the actual installed catalog, additionally set
`POE2_FILTER_BASE_NAMES` to a UTF-8 newline-delimited read-only export of
distinct `entries.name` from `base-items.sqlite`. On the local Semi-Strict
copy, 291,490 bytes round-tripped, 478 blocks and 39 Continue markers were
indexed, with no syntax errors. Missing local catalog entries were reported
as warnings rather than rewritten.
