#!/usr/bin/env python3
"""Replay exact RePoE/PoB and native Arcane Parry → Wave base-hit evidence."""
import argparse
import hashlib
import json
import re
import sqlite3
import tarfile
from pathlib import Path

from export_weapon_attack_curves import po_actions
from source_archive import read_member

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "crates/calc/src/secondary-trigger-data.json"
GEM = "Metadata/Items/Gem/SkillGemArcaneParry"
PARENT = "ArcaneParryPlayer"
CHILD = "ArcaneParryExplosionPlayer"
SECONDARY = "secondary_skill_triggered_by_primary_skill_of_gem"
LOW = "main_hand_weapon_minimum_physical_damage"
HIGH = "main_hand_weapon_maximum_physical_damage"
PIN_SKILLS = "39ca1cded54ea2d097faceb079451169d8ddfdbcd13c4f19d9a7c81806ad267b"
PIN_GEMS = "f123f38a9aad62c1836d90b57a8b0290ff047dd8169fca370e5a7618d936f1a8"


def export(catalog: Path, pob: Path, repoe: Path) -> dict:
    actions, hashes = po_actions(pob)
    with tarfile.open(repoe, "r:gz") as src:
        skill_bytes = read_member(src, "rep-skills.min.json")
        gem_bytes = read_member(src, "rep-skill_gems.min.json")
    if hashlib.sha256(skill_bytes).hexdigest() != PIN_SKILLS or hashlib.sha256(gem_bytes).hexdigest() != PIN_GEMS:
        raise ValueError("Unexpected RePoE source pin")
    skills, gems = json.loads(skill_bytes), json.loads(gem_bytes)
    if gems[GEM]["grants_skills"] != [PARENT, CHILD]:
        raise ValueError("Unexpected grant linkage")
    owner, child = skills[PARENT], skills[CHILD]
    owner_file, owner_pob = actions[PARENT]
    child_file, child_pob = actions[CHILD]
    if owner_file != child_file:
        raise ValueError("Unexpected PoB source split")
    if ("When fully imbued, your next successful" not in owner["active_skill"]["description"]
        or "When fully imbued, your next successful Parry will Trigger Arcane Wave" not in owner_pob
        or "base_deal_no_damage" not in {s["id"] for s in owner["stat_sets"][0]["static"]["stats"]}
        or child["active_skill"]["is_manually_casted"]
        or not {"Triggered", "InbuiltTrigger", "Hit", "NonWeaponAttack"} <= set(child["active_skill"]["types"])):
        raise ValueError("Unexpected owner/child activation")
    statset, = child["stat_sets"]
    stat_ids = [s["id"] for s in statset["static"]["stats"]]
    if SECONDARY not in stat_ids or f'"{SECONDARY}"' not in child_pob or stat_ids[:2] != [LOW, HIGH]:
        raise ValueError("Unexpected secondary stat-set evidence")
    pob_stats = child_pob.split("statSets = {", 1)[1]
    pob_rows = [(int(k), int(lo), int(hi)) for k, lo, hi in re.findall(
        r"\[(\d+)\] = \{ (\d+), (\d+), \d+, statInterpolation", pob_stats
    )]
    if [v[0] for v in pob_rows] != list(range(1, 41)):
        raise ValueError("Unexpected PoB rank coverage")
    db_file = catalog / "skill-gems.sqlite"
    pin = json.loads((catalog / "manifest.json").read_text(encoding="utf-8"))
    db_hash = hashlib.sha256(db_file.read_bytes()).hexdigest()
    if db_hash != pin["files"]["skill-gems.sqlite"]:
        raise ValueError("Unexpected native skill database")
    with sqlite3.connect(db_file.resolve().as_uri() + "?mode=ro&immutable=1", uri=True) as db:
        row = db.execute("SELECT detail_json FROM entries WHERE id = ?", (GEM,)).fetchone()
    if not row:
        raise ValueError("Missing native gem")
    detail = json.loads(row[0])
    if detail["state"] != "released" or [e["id"] for e in detail["effects"]] != [PARENT, CHILD]:
        raise ValueError("Unexpected native grant")
    bounds: list[list[int]] = []
    for rank, lo, hi in pob_rows:
        native = detail["effects"][1]["levels"][str(rank)]["effects"]
        line = f"{lo} to {hi} base Physical Damage"
        raw = statset["per_level"][str(rank)]["stats"]
        if ([raw[0]["value"], raw[1]["value"]] != [lo, hi]
            or not any(s["set"] == CHILD and line in s["lines"] for s in native)):
            raise ValueError(f"Rank {rank}: native / RePoE / PoB disagree")
        bounds.append([lo, hi])
    return {"schema": 1, "gem": GEM, "parent": PARENT, "child": CHILD, "base_physical": bounds,
            "repoe_skills_sha256": PIN_SKILLS, "repoe_gems_sha256": PIN_GEMS,
            "pob_file": child_file, "pob_sha256": hashes[child_file], "skills_sqlite_sha256": db_hash}


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--catalog", type=Path, default=ROOT / "data/poe2-1.0.0.4-native-seed-v1")
    p.add_argument("--pob-archive", type=Path, required=True)
    p.add_argument("--repoe-archive", type=Path, required=True)
    p.add_argument("--check", action="store_true")
    args = p.parse_args()
    encoded = json.dumps(export(args.catalog, args.pob_archive, args.repoe_archive),
                         sort_keys=True, separators=(",", ":")) + "\n"
    if args.check:
        if OUT.read_text(encoding="utf-8") != encoded:
            raise SystemExit("Secondary hit sources differ")
    else:
        OUT.write_text(encoded, encoding="utf-8")
    print("Arcane Parry → Arcane Wave: 40 exact verified Physical base-hit ranks.")


if __name__ == "__main__":
    main()
