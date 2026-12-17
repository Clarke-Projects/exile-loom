#!/usr/bin/env python3
"""Mirror verified RePoE spell-hit curves into calc without exporting DPS."""
import argparse
import hashlib
import json
import tarfile
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--check", action="store_true", help="Fail if the bundled curves differ.")
args = parser.parse_args()
root = Path(__file__).resolve().parents[1]
web = root.parent / "My build"
data = (web / "skill-editor/skill-damage.json").read_bytes()
value = json.loads(data)
with tarfile.open(web / "poe2-data/source_snapshot.tar.gz", "r:gz") as src:
    upstream = src.extractfile("rep-skills.min.json")
    assert upstream, "Missing RePoE pinned skill data"
    digest = hashlib.sha256(upstream.read()).hexdigest()
assert value["version"] == "1.0.0.4" and value["schema"] == 1
assert value["sourceSHA256"] == digest, "The browser export has different RePoE provenance"
minions = json.loads((web / "skill-editor/minion-data.json").read_bytes())
assert minions["source"] == "PathOfBuilding-PoE2 v0.26.0" and minions["schema"] == 1
with tarfile.open(web / "skill-editor/pob-skill-sources.tar.gz", "r:gz") as src:
    upstream = src.extractfile("pob/src/Data/Skills/minion.lua")
    assert upstream, "Missing PoB2 pinned minion skill data"
    assert hashlib.sha256(upstream.read()).hexdigest() == minions["hashes"]["Data/Skills/minion.lua"]
bundle = root / "crates/calc/src"
payloads = {
    "skill-damage-data.json": data,
    "minion-damage-data.json": (json.dumps(
        {key: minions[key] for key in ("schema", "source", "hashes", "rows")},
        ensure_ascii=False, separators=(",", ":")
    ) + "\n").encode(),
}
for name, payload in payloads.items():
    dest = bundle / name
    if args.check:
        assert dest.read_bytes() == payload, f"{name} differs from the pinned browser export"
    else:
        dest.write_bytes(payload)
print(f"{len(value['rows'])} pinned spell-hit references, source {digest}")
print(f"{len(minions['rows'])} pinned minion basic-action references, source {minions['source']}")
