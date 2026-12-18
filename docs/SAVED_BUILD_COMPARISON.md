# Compare saved builds
In **Builds → Compare saved builds**, explicitly select **From build** and **To build**, then press **Compare**. The pickers include class and saved ID so names need not be unique. Archived saves are available as read-only sources. Changing a selection clears the old result; the active build never changes.

The report compares these recorded inputs:

- Planned equipment by slot, including stored rolls/lines, rarity, item level, quality and sockets when present. Set II planned weapons have a separate section; a snapshot without Set II information is not treated as an empty Set II.
- Planned main gems and links by group and link position, plus recorded levels and a bound Spectre identity if present. A reordered group can report multiple field differences. Template modifier lines are not treated as selected rolls.
- Allocated passive node IDs, including main, ascendancy and distinct weapon scopes, and any known attribute choices. Local validated route edits take precedence over a snapshot route. Merely marked nodes do not count as allocated.
- Recorded character class, ascendancy and level.
- Campaign claim state and exact choice from each validated saved ledger. Missing ledgers disable this comparison; an unrecorded claim is not an explicit unclaimed reward. Hub marker links, character level, and inferred bonus totals do not establish or change a claim.

Missing values are distinct from an absent item or allocation. Unavailable domains (such as an imported guide without comparable saved records) are explained and not treated as deletions. The comparison does not merge captured in-game gear, captured gem sets, a snapshot's independent My loadout, or simulated damage. It neither edits saves nor exposes personal builds through MCP.

The headless regressions cover exact recorded rolls, linked supports, route edits, reversals, absent records and byte-for-byte unchanged disposable backups. The native regression enters through Builds and checks explicit and duplicate-name selections, displayed results, unchanged active selection and unchanged backup bytes.
