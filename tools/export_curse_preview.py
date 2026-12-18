#!/usr/bin/env python3
"""Project exact RePoE AppliesCurse actions and rank evidence from pinned SQLite."""
import argparse
import hashlib
import json
from pathlib import Path
import sqlite3

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("database", type=Path)
parser.add_argument("output", type=Path)
a = parser.parse_args()
db = sqlite3.connect(a.database.resolve().as_uri() + "?mode=ro", uri=True)
rows = []
for key, name, raw in db.execute("SELECT id,name,detail_json FROM entries ORDER BY id"):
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
        rows.append({
            "gem": key, "name": name, "action": action["id"],
            "cuttable": bool(d.get("tier") and d.get("cutting")),
            "always": action.get("always", []), "levels": levels,
            "source_row_sha256": hashlib.sha256(raw.encode()).hexdigest(),
        })
assert len(rows) == 10 and all(len(row["levels"]) == 40 for row in rows)
doc = {"schema": 1, "version": "1.0.0.4", "engine": "RePoE",
       "source_database_sha256": hashlib.sha256(a.database.read_bytes()).hexdigest(),
       "rows": rows}
a.output.write_text(json.dumps(doc, separators=(",", ":"), sort_keys=True) + "\n")
