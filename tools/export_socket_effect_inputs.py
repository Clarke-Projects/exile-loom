"""Generate a small, typed ordinary rune subset. Does not read any user socket save."""
import hashlib
import json
import re
import sqlite3
import sys
import tarfile
from pathlib import Path

from source_archive import read_member

root = Path(__file__).resolve().parents[1]
web = root.parent / "My build"
release = root / "data/poe2-1.0.0.4-native-seed-v1"
manifest = json.loads((release / "manifest.json").read_text())
assert manifest["schema"] == 1 and manifest["id"] == release.name
assert manifest["catalog_sha256"] == "9f06d1ece1ec7e3b9b52d8dc8ea756caa0054a656259759fa9039288d6302d72"
sha = lambda p: hashlib.sha256(p.read_bytes()).hexdigest()
dbfile = release / "augments.sqlite"
assert sha(dbfile) == manifest["files"]["augments.sqlite"]
with sqlite3.connect(dbfile.as_uri() + "?mode=ro&immutable=1", uri=True) as db:
    assert db.execute("PRAGMA quick_check").fetchone()[0] == "ok"
    native = {i: (n, json.loads(d)) for i, n, d in db.execute("SELECT id,name,detail_json FROM entries")}
rawfile = web / "poe2-data/source_snapshot.tar.gz"
with tarfile.open(rawfile) as tar:
    raw_augments = json.loads(read_member(tar, "rep-augments.min.json"))
pobfile = web / "gear-editor/pob-gear-sources.tar.gz"
pob_caps = {}
with tarfile.open(pobfile) as tar:
    for f in tar:
        if f.isfile() and f.name.startswith("pob/src/Data/Bases/"):
            raw = read_member(tar, f).decode()
            for id, fields in re.findall(r'itemBases\["([^"]+)"\]\s*=\s*\{(.*?)^\}', raw, re.MULTILINE | re.DOTALL):
                if m := re.search(r'^\s*socketLimit\s*=\s*(\d+)', fields, re.MULTILINE):
                    pob_caps[id] = int(m[1])

pinned_bases = {
    "main": ("Metadata/Items/Weapons/OneHandWeapons/Wands/FourWand2", "Wands", "Wand or Staff"),
    "head": ("Metadata/Items/Armours/Helmets/FourHelmetInt8Endgame", "Helmets", "Armour"),
    "body": ("Metadata/Items/Armours/BodyArmours/FourBodyInt8Endgame", "Body Armours", "Armour"),
    "gloves": ("Metadata/Items/Armours/Gloves/FourGlovesInt6Endgame", "Gloves", "Armour"),
}
base_rows = {}
for slot, (id, native_category, target) in pinned_bases.items():
    ceil = pob_caps[id]
    assert ceil in (3, 4)
    base_rows[slot] = {"id": id, "native_category": native_category, "target": target,
                          "native_ceiling_including_special": ceil,
                          "checked_ordinary_scope": 2 if slot == "body" else 1}
ordinary = {
    "RuneEnhance": {
        "Wand or Staff": ("spell_damage_+%", False, 40),
        "Armour": ("local_armour_and_evasion_and_energy_shield_+%", True, 16)},
    "RuneEnhanceGreater": {
        "Wand or Staff": ("spell_damage_+%", False, 50),
        "Armour": ("local_armour_and_evasion_and_energy_shield_+%", True, 18)},
}
for name, element in (("RuneCold", "cold"), ("RuneFire", "fire"), ("RuneLightning", "lightning")):
    for suffix, res, gain in (("", 14, 14), ("Greater", 18, 16)):
        ordinary[name+suffix] = {"Armour": (f"base_{element}_damage_resistance_%", False, res)}
        if element == "cold":
            ordinary[name+suffix]["Wand or Staff"] = ("non_skill_base_all_damage_%_to_gain_as_cold", False, gain)

rune_rows = {}
for short, targets in ordinary.items():
    id = "Metadata/Items/SoulCores/" + short
    name, details = native[id]
    assert details["state"] == "released"
    row = details["augment"]
    assert row == raw_augments[id] and not row.get("limit")
    assert row["type_name"] == "[Rune|Rune]"
    assert row["required_level"] == (30 if short.endswith("Greater") else 15)
    out = {}
    for target, (code, local, amount) in targets.items():
        group = row["categories"][target]
        assert group["target"] == target
        assert group["stats"] == [{"id":code, "local":local}] and len(group["stat_text"]) == 1
        label = re.sub(r"\[([^\[\]]+)\]", lambda m:m[1].split("|")[-1], group["stat_text"][0])
        assert re.findall(r"(?<![\w.])[+-]?\d+(?:\.\d+)?", label) == [str(amount)] or re.findall(r"(?<![\w.])[+-]?\d+(?:\.\d+)?", label) == ["+"+str(amount)]
        assert not any(x in label.lower() for x in (" while "," if "," per "," during "," reduced","less "))
        out[target] = {"stat_id":code,"local":local,"amount":amount,"label":label}
    rune_rows[id] = {"name": name,"required_level": row["required_level"],"targets": out}

fixture = root / "assets/preview/planned-input.json"
known = json.loads(fixture.read_text())
assert known["catalog"] == "1.0.0.4"
for slot, row in base_rows.items():
    original = next(o for o in known["items"] if o["slot"] == slot)
    assert (original["id"], original["category"]) == (row["id"], row["native_category"])
out = {"schema": 1,"ruleset": known["catalog"],"tree_revision": known["tree_revision"],"native_dataset": manifest["id"],
           "source_sha256": {"pinned_native_augments":sha(dbfile),"pinned_repoe":sha(rawfile),"pinned_pob_bases":sha(pobfile)},
           "bases": base_rows,"runes": rune_rows}
path = root / "assets/preview/socket-effect-inputs.json"
text = json.dumps(out,ensure_ascii=False,indent=2,sort_keys=True)+"\n"
if "--check" in sys.argv:
    assert path.read_text()==text
else:
    path.write_text(text)
