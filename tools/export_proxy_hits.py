#!/usr/bin/env python3
"""Check exact native trap/totem grants; emit only verified proxy weapon hits."""
import argparse
import hashlib
import json
import sqlite3
import tarfile
from pathlib import Path

from export_weapon_attack_curves import (
    SUPPORTED_TYPES,
    WEAPON_TYPE,
    direct_table,
    po_actions,
    reviewed_loaded_parts,
)
from source_archive import read_member

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "crates/calc/src/proxy-hit-data.json"
OFFICIAL = "https://www.pathofexile.com/forum/view-thread/3826682"
OWNERSHIP = {
    # These are the exact IDs behind the three named direct totem attacks for
    # which GGG documents equipped-weapon inheritance and both data sources
    # identify a single child action with independent coefficients.
    "SiegeBallistaPlayer": "SiegeBallistaProjectilePlayer",
    "ArtilleryBallistaPlayer": "ArtilleryBallistaProjectilePlayer",
    "ShockwaveTotemPlayer": "ShockwaveTotemQuakePlayer",
}
ROLES = {"SummonsTotem", "ThrowsTrap", "UsedByProxy", "TriggeredByTrap", "UsedByTotem"}


def export(catalog: Path, archive: Path, repoe: Path) -> dict:
    actions, hashes = po_actions(archive)
    with tarfile.open(repoe, "r:gz") as src:
        skill_bytes = read_member(src, "rep-skills.min.json")
        gem_bytes = read_member(src, "rep-skill_gems.min.json")
    if hashlib.sha256(skill_bytes).hexdigest() != "39ca1cded54ea2d097faceb079451169d8ddfdbcd13c4f19d9a7c81806ad267b":
        raise ValueError("Unexpected RePoE skill pin")
    if hashlib.sha256(gem_bytes).hexdigest() != "f123f38a9aad62c1836d90b57a8b0290ff047dd8169fca370e5a7618d936f1a8":
        raise ValueError("Unexpected RePoE gem pin")
    skills, gems = json.loads(skill_bytes), json.loads(gem_bytes)
    db_file = catalog / "skill-gems.sqlite"
    db_hash = hashlib.sha256(db_file.read_bytes()).hexdigest()
    pin = json.loads((catalog / "manifest.json").read_text(encoding="utf-8"))
    if db_hash != pin["files"]["skill-gems.sqlite"]:
        raise ValueError("Unexpected native skill database")
    rows, gaps = {}, {}
    with sqlite3.connect(db_file.resolve().as_uri() + "?mode=ro&immutable=1", uri=True) as db:
        records = db.execute("SELECT id,name,detail_json FROM entries ORDER BY id")
        for gem_id, name, json_detail in records:
            detail = json.loads(json_detail)
            effects = detail.get("effects", [])
            proxy = [e for e in effects if ROLES & set(e.get("types", []))]
            owners = [e for e in proxy if {"SummonsTotem", "ThrowsTrap"} & set(e["types"])]
            if detail.get("state") != "released" or not owners:
                continue
            ids = [e["id"] for e in proxy]
            owner = owners[0]
            child_id = OWNERSHIP.get(owner["id"])
            if child_id is None:
                if "ThrowsTrap" in owner["types"]:
                    reason = "The pinned skill coefficients do not establish which TrapTool base damage fields feed the detonation. The installed client verifies the TrapTool requirement, but its class-specific damage stat links are absent; no weapon-base projection is assumed."
                    if len(ids) == 1:
                        reason = "No exact trap detonation Hit action granted by this native row."
                elif any("Spell" in e["types"] and "Hit" in e["types"] for e in proxy):
                    reason = "Flat spell child is already a raw intrinsic proxy hit; no verified proxy-specific modifier inheritance."
                else:
                    reason = "No independently ranked built-in weapon Hit child; requires socketed-skill or triggered-effect evidence."
                gaps[gem_id] = {"actions": ids, "reason": reason}
                continue
            released = [e for e in proxy if e["id"] == child_id]
            if len(effects) != 2 or len(owners) != 1 or len(released) != 1:
                raise ValueError(f"Native owner/child action identity drift: {gem_id}")
            if set(gems[gem_id]["grants_skills"]) != set(ids):
                raise ValueError(f"RePoE proxy grant list differs: {gem_id}")
            child = released[0]
            if not {"UsedByProxy", "UsedByTotem", "Attack", "Hit"} <= set(child["types"]):
                raise ValueError(f"Unverified proxy hit role: {child_id}")
            if any(set(e["types"]) != set(skills[e["id"]]["active_skill"]["types"]) for e in proxy):
                raise ValueError("Proxy role differs from the native pinned source")
            file, body = actions[child_id]
            supported = sorted(
                SUPPORTED_TYPES[k] for k, flag in WEAPON_TYPE.findall(direct_table(body, 1, "weaponTypes") or "")
                if flag == "true" and k in SUPPORTED_TYPES
            )
            parts, omitted = reviewed_loaded_parts(body, skills[child_id]["stat_sets"])
            if not supported or not parts:
                raise ValueError(f"Proxy weapon or ranked components no longer verified: {child_id}")
            rows[gem_id] = {
                "name": name, "owner": owner["id"], "child": child_id, "file": file,
                "weapon_categories": supported, "parts": parts, "omitted_parts": omitted,
            }
    if len(rows) != len(OWNERSHIP):
        raise ValueError("Reviewed totem table is incomplete")
    return {"schema": 1, "equipped_weapon_source": OFFICIAL, "pob_sha256": hashes, "rows": rows, "gaps": gaps}


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--catalog", type=Path, default=ROOT / "data/poe2-1.0.0.4-native-seed-v1")
    p.add_argument("--pob-archive", type=Path, required=True)
    p.add_argument("--repoe-archive", type=Path, required=True)
    p.add_argument("--check", action="store_true")
    args = p.parse_args()
    table = export(args.catalog, args.pob_archive, args.repoe_archive)
    encoded = json.dumps(table, sort_keys=True, ensure_ascii=False, separators=(",", ":")) + "\n"
    if args.check:
        if OUT.read_text(encoding="utf-8") != encoded:
            raise SystemExit("Pinned proxy report differs")
    else:
        OUT.write_text(encoded, encoding="utf-8")
    print(f"{len(table['rows'])} exact totem weapon owners, {sum(len(r['parts']) for r in table['rows'].values())} ranked hit components; {len(table['gaps'])} explicit exclusions")


if __name__ == "__main__":
    main()
