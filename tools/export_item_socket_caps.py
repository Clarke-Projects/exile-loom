#!/usr/bin/env python3
"""Pin the offline planner's exact PoB base socket ceilings (not unlocks)."""
import argparse
import hashlib
import json
import re
from pathlib import Path


def socket_caps(html: str) -> dict:
    match = re.search(
        r'<script id="item-socket-data" type="application/json">(.*?)</script>',
        html,
        re.DOTALL,
    )
    if match is None:
        raise ValueError("Offline planner is missing the item-socket-data JSON section")
    raw = match[1]
    values = json.loads(raw)["caps"]
    caps = {
        item: ceiling
        for item, ceiling in values.items()
        if item.startswith("Metadata/Items/")
        and type(ceiling) is int
        and 1 <= ceiling <= 6
    }
    return {
        "schema": 1,
        "source_section_sha256": hashlib.sha256(raw.encode()).hexdigest(),
        "caps": caps,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("html", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    output = socket_caps(args.html.read_text(encoding="utf-8"))
    if len(output["caps"]) <= 800:
        raise ValueError("Expected more than 800 pinned raw base socket ceilings")
    args.output.write_text(json.dumps(output, sort_keys=True, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
