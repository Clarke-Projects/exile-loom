#!/usr/bin/env python3
"""Mirror verified RePoE spell-hit curves into calc without exporting DPS."""
import argparse
import hashlib
import json
import re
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
    source_bytes = upstream.read()
    digest = hashlib.sha256(source_bytes).hexdigest()
assert value["version"] == "1.0.0.4" and value["schema"] == 1
assert value["sourceSHA256"] == digest, "The browser export has different RePoE provenance"
# Named native rows must agree with the exact source's set identity, type,
# area flag, base crit (where recorded), and full numerical level curve.
reviewed_path = root / "crates/calc/src/reviewed-spell-components.json"
reviewed = json.loads(reviewed_path.read_bytes())
archived_skills = json.loads(source_bytes)
verified_components = 0
for gem, profile in reviewed.items():
    curve = value["rows"][gem]
    action = archived_skills[profile["action"]]
    active = action["active_skill"]
    assert curve["skill"] == profile["action"]
    assert active["is_manually_casted"] and {"Spell", "Hit"} <= set(active["types"])
    assert not set(active["types"]) & {"Triggered", "InbuiltTrigger", "UsedByProxy", "MinionSkill"}
    for index, (entry, part, raw) in enumerate(
        zip(profile["components"], curve["parts"], action["stat_sets"], strict=True), 1
    ):
        assert entry["id"] == raw["id"] and entry["label"] == raw["label"][0]
        assert part["label"] == f"Stat set {index}"
        flags = {s["id"]: s.get("value", 1) for s in raw.get("static", {}).get("stats", [])}
        assert part["area"] == (flags.get("is_area_damage") == 1)
        assert "tooltip" not in part, "Do not infer cadence for multi-part effects"
        source_crit = raw.get("static", {}).get("crit_chance")
        assert entry.get("crit") == (source_crit / 100 if source_crit is not None else None)
        typ = part["type"]
        stat_key = f"spell_minimum_base_{typ}_damage\nspell_maximum_base_{typ}_damage"
        levels = {
            level: list(map(int, match.groups()))
            for level, row in raw["per_level"].items()
            if (match := re.fullmatch(
                r"Deals (\d+) to (\d+) \[(?:[^\]]+\|)?\w+\] Damage",
                row["stat_text"].get(stat_key, ""),
            ))
        }
        assert part["levels"] == levels, f"{entry['id']} hit range drift"
        if entry.get("condition") == "fire-infusion":
            assert "consumes] a [fire] [elementalinfusion|infusion]" in active["description"].casefold()
            assert any("firebolt" in text.casefold() for text in [active["description"], entry["label"]])
        else:
            assert entry.get("condition") is None
        verified_components += 1
print(f"{verified_components} named native component curves match pinned raw RePoE")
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
