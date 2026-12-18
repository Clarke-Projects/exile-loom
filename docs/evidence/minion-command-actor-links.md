# Portable minion command source replay

The archive-based audit reproduces exact skill/gem rows, summon ownership,
child action mechanics, coefficients, rank curves and timings. The project
skills archive does not contain PoB2's aggregate Data/Minions.lua. Its
two relevant actor skill lists are a reviewed provenance extract in the
adjacent JSON, pinned by SHA-256. Portable verification is not an
independent full-file replay of that upstream actor database.

For a full independent replay, put the original, hash-pinned PoB2 v0.26.0
`Data/Minions.lua`, `Data/Skills/act_int.lua` and `Data/Skills/minion.lua`
in one private directory (unchanged). Run:

```sh
python3 tools/export_minion_commands.py --pob-dir "$EXACT_POB_DIRECTORY" \
  --repoe-archive "../My build/poe2-data/source_snapshot.tar.gz" --check
```

This checks the raw aggregate SHA-256, extracts both actor skill lists, and
requires exact equality with the portable provenance JSON. The remaining
checks use the same pinned source materials in either mode.
