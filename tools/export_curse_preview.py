#!/usr/bin/env python3
"""Project exact RePoE AppliesCurse actions and rank evidence from pinned SQLite."""
import argparse
import hashlib
import json
import sqlite3
from contextlib import closing
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("database", type=Path)
parser.add_argument("output", type=Path)
a = parser.parse_args()
with closing(sqlite3.connect(a.database.resolve().as_uri() + "?mode=ro", uri=True)) as db:
    entries = db.execute("SELECT id,name,detail_json FROM entries ORDER BY id").fetchall()

rows = []
for key, name, raw in entries:
    d = json.loads(raw)
    if d.get("state") != "released":
        continue
    for action in d.get("effects", []):
        if "AppliesCurse" not in action.get("types", []):
            continue
        levels = {
            level: [{"id": group["set"], "lines": group["lines"]}
                    for group in rank.get("effects", [])]
            for level, rank in action.get("levels", {}).items()
        }
        if len(levels) != 40:
            raise ValueError(f"{key}/{action['id']}: expected 40 ranked rows, got {len(levels)}")
        rows.append({
            "gem": key, "name": name, "action": action["id"],
            "cuttable": bool(d.get("tier") and d.get("cutting")),
            "always": action.get("always", []), "levels": levels,
            "source_row_sha256": hashlib.sha256(raw.encode()).hexdigest(),
        })
if len(rows) != 10:
    raise ValueError(f"expected 10 curse actions, got {len(rows)}")
doc = {"schema": 1, "version": "1.0.0.4", "engine": "RePoE",
       "source_database_sha256": hashlib.sha256(a.database.read_bytes()).hexdigest(),
       "rows": rows}
a.output.write_text(json.dumps(doc, separators=(",", ":"), sort_keys=True) + "\n")
