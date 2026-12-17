#!/usr/bin/env python3
"""Compact native editor records from the verified release catalog."""
import argparse
import hashlib
import json
import re
import sqlite3
import tarfile
from pathlib import Path

root = Path(__file__).resolve().parents[1]
src = root / "data/poe2-1.0.0.4-native-seed-v1"
destination = root / "assets/preview/gem-picker.json"
cutting_destination = root / "assets/preview/gem-cutting-tiers.json"
p = argparse.ArgumentParser()
p.add_argument("--check", action="store_true")
args = p.parse_args()
rules = json.loads((root / "assets/preview/gem-layout-rules.json").read_text())["rows"]
rows, hashes, cutting_tiers = {}, {}, {}
legacy = root.parent / "My build"
def member(archive, name, sha256):
    with tarfile.open(legacy / archive) as tar:
        f = tar.extractfile(name)
        assert f is not None, name
        raw = f.read()
    assert hashlib.sha256(raw).hexdigest() == sha256, f"source changed: {name}"
    hashes[name] = sha256
    return raw

src_archive = "poe2-data/source_snapshot.tar.gz"
source_skills = json.loads(member(src_archive,"rep-skills.min.json",
    "39ca1cded54ea2d097faceb079451169d8ddfdbcd13c4f19d9a7c81806ad267b"))
source_gems = json.loads(member(src_archive,"rep-skill_gems.min.json",
    "f123f38a9aad62c1836d90b57a8b0290ff047dd8169fca370e5a7618d936f1a8"))
ignore_minion = set()
for filename, checksum in (
    ("sup_int.lua","231e91fe586468f39b30bb25901595c695d301944286d2217a4d4b59dc963200"),
    ("sup_str.lua","8705d533b66f3e7d11015322e6944ed857563ede114ab46cb3718083586098ce"),
    ("sup_dex.lua","e91ac18bc49973a7016b47465c8ace1cb7ecac362fb45cacc02cd21aa1992652"),
):
    text = member("skill-editor/pob-skill-sources.tar.gz", "pob/src/Data/Skills/" + filename, checksum).decode()
    ignore_minion.update(k for k, body in re.findall(r'^skills\["([^"]+)"\]\s*=\s*\{(.*?)^\}', text, re.MULTILINE | re.DOTALL)
        if re.search(r'\bignoreMinionTypes\s*=\s*true\b',body))
assert len(ignore_minion) == 151

for file, role in (("skill-gems.sqlite", "skill"), ("support-gems.sqlite", "support")):
    path = src / file
    hashes[file] = hashlib.sha256(path.read_bytes()).hexdigest()
    with sqlite3.connect(path.resolve().as_uri() + "?mode=ro", uri=True) as db:
        for id, name, raw in db.execute("SELECT id,name,detail_json FROM entries ORDER BY id"):
            d, r = json.loads(raw), rules.get(id)
            if not r or r["refOnly"] or r["role"] == "item" or d["state"] != "released":
                continue
            effects = d.get("effects", [])
            lines = list(dict.fromkeys(l for e in effects for l in e.get("always", [])))
            source_gem = source_gems[id]
            native_effects = source_gem["grants_skills"]
            if role == "skill" and r["role"] == "skill":
                tier = source_gem["crafting_level"]
                if 1 <= tier <= 20 and source_gem.get("crafting_types"):
                    assert d["tier"] == tier and d["cutting"] == source_gem["crafting_types"], id
                    cutting_tiers[id] = tier
            mults = {m for e in effects if isinstance(m := e.get("static", {}).get("cost_multiplier"), int)}
            if role == "support" and not mults:
                mults = {m for key in native_effects if isinstance(
                    m := source_skills.get(key, {}).get("per_level", {}).get("1", {}).get("cost_multiplier"), int)}
            if role == "support" and len(mults) != 1:
                continue
            actual_tags = [(source_skills.get(key, {}).get("active_skill") or {}).get("minion_types", [])
                for key in native_effects]
            minion_tags = next((x for x in actual_tags if x), [])
            rows[id] = dict(
                id=id, name=name, art=(d.get("art") or "").removeprefix("assets/"),
                lv=None, mult=next(iter(mults)) if role == "support" else None,
                stat=lines, tags=r["tags"], links=[],
                **({ "recommended": d.get("recommended", []),
                     "effect_tags": [e["types"] for e in effects if e.get("types")],
                     "minion_tags": minion_tags}
                    if role == "skill" else {"ignore_minion":any(k in ignore_minion for k in native_effects)}),
            )
text = json.dumps({"schema": 1, "catalog": "1.0.0.4", "source_sha256": hashes, "rows": rows}, sort_keys=True, ensure_ascii=False, separators=(",",":")) + "\n"
cutting_text = json.dumps({"schema": 1, "catalog": "1.0.0.4",
                           "source_sha256": hashes["rep-skill_gems.min.json"],
                           "tiers": cutting_tiers}, sort_keys=True, indent=2) + "\n"
if args.check:
    assert destination.read_text() == text, "gem picker records changed"
    assert cutting_destination.read_text() == cutting_text, "cutting tiers changed"
else:
    destination.write_text(text)
    cutting_destination.write_text(cutting_text)
print(f"Verified {len(rows)} exact editor gem records and {len(cutting_tiers)} cutting tiers")
