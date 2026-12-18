#!/usr/bin/env python3
"""Bind pinned PoB2 support reservation multipliers to their exact released gem IDs."""

import argparse
import hashlib
import json
import re
import sqlite3
import tarfile
from pathlib import Path
from typing import TypedDict

from source_archive import read_member


class Row(TypedDict):
    action: str
    percent: int
    file: str


class Projection(TypedDict):
    schema: int
    version: str
    support_database_sha256: str
    files: dict[str, str]
    rows: dict[str, Row]


ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "crates/calc/src/support-reservation.json"
PINNED_FILES = {
    "sup_dex.lua": "e91ac18bc49973a7016b47465c8ace1cb7ecac362fb45cacc02cd21aa1992652",
    "sup_int.lua": "231e91fe586468f39b30bb25901595c695d301944286d2217a4d4b59dc963200",
    "sup_str.lua": "8705d533b66f3e7d11015322e6944ed857563ede114ab46cb3718083586098ce",
}
SUPPORT = re.compile(r'^skills\["([^"]+)"\]\s*= \{\n', re.MULTILINE)
MULT = re.compile(r"\breservationMultiplier = (-?[0-9]+),")
RANK = re.compile(r"^\s*\[1\] = \{ levelRequirement = 0, [^\r\n]+", re.MULTILINE)


def project(native: Path, archive: Path) -> Projection:
    by_action: dict[str, Row] = {}
    files: dict[str, str] = {}
    with tarfile.open(archive, "r:gz") as source:
        for colour in ("str", "dex", "int"):
            file = f"sup_{colour}.lua"
            raw = read_member(source, f"pob/src/Data/Skills/{file}")
            files[file] = hashlib.sha256(raw).hexdigest()
            if files[file] != PINNED_FILES[file]:
                raise ValueError(f"Unexpected PoB2 source pin: {file}")
            text = raw.decode("utf-8")
            headers = list(SUPPORT.finditer(text))
            for i, header in enumerate(headers):
                end = headers[i + 1].start() if i + 1 < len(headers) else len(text)
                body = text[header.end() : end]
                if not MULT.search(body):
                    continue
                levels = body.split("\n\tlevels = {\n", 1)[1].split("\n\t},", 1)[0]
                match = RANK.fullmatch(levels)
                matches = MULT.findall(levels)
                action = header[1]
                if not match or len(matches) != 1 or action in by_action:
                    raise ValueError(
                        f"Unverified reservation multiplier rank or action: {action}"
                    )
                value = int(matches[0])
                if value == 0 or not -99 <= value <= 100:
                    raise ValueError(
                        f"Unverified reservation multiplier: {action} {value}"
                    )
                by_action[action] = {"action": action, "percent": value, "file": file}
    database = native / "support-gems.sqlite"
    db_hash = hashlib.sha256(database.read_bytes()).hexdigest()
    pin = json.loads((native / "manifest.json").read_text(encoding="utf-8"))
    if db_hash != pin["files"][database.name]:
        raise ValueError("Unexpected native support catalogue pin")
    rows: dict[str, Row] = {}
    seen: set[str] = set()
    with sqlite3.connect(
        database.resolve().as_uri() + "?mode=ro&immutable=1", uri=True
    ) as db:
        for gem_id, detail in db.execute(
            "SELECT id,detail_json FROM entries ORDER BY id"
        ):
            row = json.loads(detail)
            effects = [
                e for e in row["effects"] if isinstance(e.get("supportRules"), dict)
            ]
            hit = [e["id"] for e in effects if e["id"] in by_action]
            if not hit:
                continue
            if (
                len(effects) != 1
                or len(hit) != 1
                or hit[0] in seen
                or row["state"] != "released"
            ):
                raise ValueError(
                    f"Unverified pairing of released support and effect: {gem_id}"
                )
            seen.add(hit[0])
            rows[gem_id] = by_action[hit[0]]
    if seen != set(by_action) or len(rows) != 8:
        raise ValueError(f"Support reservation corpus drift: {seen!r}")
    return {
        "schema": 1,
        "version": "0.26.0",
        "support_database_sha256": db_hash,
        "files": files,
        "rows": rows,
    }


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument(
        "--catalog", type=Path, default=ROOT / "data/poe2-1.0.0.4-native-seed-v1"
    )
    p.add_argument("--pob-archive", type=Path, required=True)
    p.add_argument("--check", action="store_true")
    args = p.parse_args()
    table = project(args.catalog, args.pob_archive)
    encoded = json.dumps(table, sort_keys=True, separators=(",", ":")) + "\n"
    if args.check:
        if OUT.read_text(encoding="utf-8") != encoded:
            raise SystemExit("Pinned Spirit support report differs")
    else:
        OUT.write_text(encoded, encoding="utf-8")
    print(
        f"{len(table['rows'])} released support reservation multipliers independently verified."
    )


if __name__ == "__main__":
    main()
