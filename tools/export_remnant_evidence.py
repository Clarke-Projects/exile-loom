#!/usr/bin/env python3
"""Index exact static remnant-related actions from the pinned game-data catalog."""

import argparse
import hashlib
import json
import re
import sqlite3
from contextlib import closing
from pathlib import Path
from typing import Any

RELEVANT_LINE = re.compile(r"\b(remnants?|flames? of chayula|ancient blooms?)\b", re.IGNORECASE)


PINNED_DATABASES = {
    "skill-gems.sqlite": "c803d4317e5f9eb8d001bfd52ca00e765b2844f370105ebd7a95f288fbf91478",
    "support-gems.sqlite": "c3036cd986dcd999851117427e2dbd0e9f2a6e38092b12692d592ec3d3c21bd6",
}


def project(database: Path) -> dict[str, Any]:
    """Collect tagged actions and exact supporting tooltip text, without interpreting it."""
    digest = hashlib.sha256(database.read_bytes()).hexdigest()
    if digest != PINNED_DATABASES.get(database.name):
        raise ValueError(f"{database.name}: not the pinned RePoE input ({digest})")
    records = []
    with closing(sqlite3.connect(database.resolve().as_uri() + "?mode=ro&immutable=1", uri=True)) as db:
        for gem_id, name, raw in db.execute("SELECT id,name,detail_json FROM entries ORDER BY id"):
            source = json.loads(raw)
            if source.get("state") != "released":
                continue
            for action in source.get("effects", []):
                types = action.get("types", [])
                rules = action.get("supportRules", {})
                always = action.get("always", [])
                ranked_matches = {
                    level: [
                        {"set": group["set"], "lines": group["lines"]}
                        for group in rank.get("effects", [])
                        if any(RELEVANT_LINE.search(line) for line in group["lines"])
                    ]
                    for level, rank in action.get("levels", {}).items()
                }
                ranked_matches = {level: groups for level, groups in ranked_matches.items() if groups}
                reasons = [
                    reason
                    for reason, matched in (
                        ("generates-remnants", "GeneratesRemnants" in types),
                        ("cannot-share", "RemnantCannotBeShared" in types),
                        ("support-allows-remnant-generator", "GeneratesRemnants" in rules.get("allowed_types", [])),
                        ("support-adds-remnant-generation", "GeneratesRemnants" in rules.get("added_types", [])),
                        ("remnant-tooltip", any(RELEVANT_LINE.search(line) for line in always) or ranked_matches),
                    )
                    if matched
                ]
                if not reasons:
                    continue
                records.append({
                    "gem_id": gem_id,
                    "name": name,
                    "action_id": action["id"],
                    "tier": source.get("tier"),
                    "cutting": source.get("cutting", []),
                    "tags": source.get("tags", []),
                    "types": types,
                    "support_rules": rules,
                    "static": action.get("static", {}),
                    "always": always,
                    "ranked_matching_stat_sets": ranked_matches,
                    "selection_evidence": reasons,
                    "source_row_sha256": hashlib.sha256(raw.encode()).hexdigest(),
                })
    return {
        "source_database_sha256": digest,
        "actions": records,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("seed_dir", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    output = {"schema": 1, "version": "1.0.0.4", "engine": "RePoE"}
    output.update({
        key: project(args.seed_dir / filename)
        for key, filename in (
            ("active", "skill-gems.sqlite"),
            ("support", "support-gems.sqlite"),
        )
    })
    args.output.write_text(json.dumps(output, separators=(",", ":"), sort_keys=True) + "\n")


if __name__ == "__main__":
    main()
