#!/usr/bin/env python3
"""Pin the offline planner's exact PoB base socket ceilings (not unlocks)."""
import argparse
import hashlib
import json
from pathlib import Path
import re

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("html", type=Path)
parser.add_argument("output", type=Path)
args = parser.parse_args()
raw = re.search(r'<script id="item-socket-data" type="application/json">(.*?)</script>',
                args.html.read_text(), re.S)[1]
values = json.loads(raw)["caps"]
caps = {i: n for i, n in values.items()
        if i.startswith("Metadata/Items/") and isinstance(n, int) and 1 <= n <= 6}
assert len(caps) > 800
output = {"schema": 1, "source_section_sha256": hashlib.sha256(raw.encode()).hexdigest(),
          "caps": caps}
args.output.write_text(json.dumps(output, sort_keys=True, indent=2) + "\n")
