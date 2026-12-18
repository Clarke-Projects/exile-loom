#!/usr/bin/env python3
"""Replay ordinary primary projectile DPS contracts without evaluating combat."""

import argparse
import hashlib
import json
import re
import sqlite3
import tarfile
from pathlib import Path

from export_secondary_triggers import PIN_GEMS, PIN_SKILLS
from export_weapon_attack_curves import direct_table, po_actions
from source_archive import read_member

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "crates/calc/src/repeatable-projectile-data.json"
GEM = "Metadata/Items/Gems/SkillGemFrostbolt"
PRIMARY = "FrostboltPlayer"
SECONDARY = "FrostboltExplosionPlayer"
DAMAGE_STAT = re.compile(r"Deals (\d+) to (\d+) Cold Damage")
BLOCKED = {
    "Attack", "Buff", "Cooldown", "StoredUses", "Channel", "Minion", "MinionSkill",
    "SkillGrantedBySupport", "UsedByProxy", "Triggered", "InbuiltTrigger",
    "Totem", "Trap", "HasReservation", "Limit", "ConsumesCharges", "ConsumesInfusion",
    "Sustained", "OngoingSkill", "Persistent",
}


def export(catalog: Path, pob: Path, repoe: Path) -> dict:
    src, hashes = po_actions(pob)
    with tarfile.open(repoe, "r:gz") as archive:
        skill_bytes = read_member(archive, "rep-skills.min.json")
        gem_bytes = read_member(archive, "rep-skill_gems.min.json")
    if (hashlib.sha256(skill_bytes).hexdigest(), hashlib.sha256(gem_bytes).hexdigest()) != (PIN_SKILLS, PIN_GEMS):
        raise ValueError("Unexpected RePoE pin")
    skills, gems = json.loads(skill_bytes), json.loads(gem_bytes)
    db_path = catalog / "skill-gems.sqlite"
    db_hash = hashlib.sha256(db_path.read_bytes()).hexdigest()
    if db_hash != json.loads((catalog / "manifest.json").read_text())["files"][db_path.name]:
        raise ValueError("Unexpected native skill database")
    with sqlite3.connect(db_path.resolve().as_uri() + "?mode=ro&immutable=1", uri=True) as db:
        raw, = db.execute("SELECT detail_json FROM entries WHERE id=?", (GEM,)).fetchone()
        detail = json.loads(raw)
    native, = detail["effects"]
    skill = skills[PRIMARY]
    action = skill["active_skill"]
    types = set(native["types"])
    expected = {"Spell", "Hit", "Projectile", "ProjectilesFromUser"}
    if (detail["state"] != "released" or not detail["cutting"]
            or native["id"] != PRIMARY or gems[GEM]["grants_skills"] != [PRIMARY]
            or not action["is_manually_casted"] or action["is_skill_totem"]
            or not expected <= types or types & BLOCKED or types != set(action["types"])):
        raise ValueError("Unexpected owner/actor or timing constraints")
    primary, explosion = skill["stat_sets"]
    if ([primary["id"], explosion["id"]] != [PRIMARY, SECONDARY]
            or [primary["label"][0], explosion["label"][0]] != ["Projectile", "Explosion"]
            or "always_pierce" not in {stat["id"] for stat in primary["static"]["stats"]}
            or "explodes on colliding with terrain" not in action["description"]):
        raise ValueError("Primary and alternate components no longer separate as expected")
    file, lua = src[PRIMARY]
    cast = re.search(r"^\tcastTime = ([\d.]+),", lua, flags=re.MULTILINE)
    if cast is None or float(cast[1]) * 1000 != skill["cast_time"] or native["castMs"] != skill["cast_time"]:
        raise ValueError("Inconsistent action cast time")
    if "active_skill_projectile_damage_+%_final_if_pierced_enemy" not in lua:
        raise ValueError("After-pierce scope must be reviewed again")
    lua_levels = direct_table(lua, 1, "levels")
    table = direct_table(lua, 1, "statSets")
    components = re.split(r"^\t\t\[\d+\] = \{", table, flags=re.MULTILINE)[1:]
    if len(components) != 2 or 'label = "Projectile"' not in components[0] or 'label = "Explosion"' not in components[1]:
        raise ValueError("Inconsistent PoB component names")
    projectile = direct_table(components[0], 3, "levels")
    crit = primary["static"]["crit_chance"] / 100
    ranges: list[list[int]] = []
    for rank in map(str, range(1, 41)):
        owner_row = re.search(rf"\[{rank}\] = \{{ (.*) \}},", lua_levels)
        hit_row = re.search(rf"\[{rank}\] = \{{ (\d+), (\d+), ", projectile)
        native_rank = native["levels"][rank]
        if (owner_row is None or f"critChance = {crit:g}," not in owner_row[1]
                or re.search(r"cooldown|storedUses|attackSpeedMultiplier|additionalAttackTime", owner_row[1])
                or "cooldown" in native_rank or "storedUses" in native_rank
                or hit_row is None):
            raise ValueError(f"{rank}: mismatched action or projectile rank")
        base_lo, base_hi = (int(hit_row[1]), int(hit_row[2]))
        repoe_bounds = [part["value"] for part in primary["per_level"][rank]["stats"][:2]]
        expected_set, = [part for part in native_rank["effects"] if part["set"] == "Projectile"]
        native_bounds, = [m for line in expected_set["lines"] if (m := DAMAGE_STAT.fullmatch(line))]
        if [base_lo, base_hi] != repoe_bounds or [base_lo, base_hi] != [int(v) for v in native_bounds.groups()]:
            raise ValueError(f"{rank}: native / RePoE / PoB primary hit mismatch")
        if not any(part["set"] == "Explosion" for part in native_rank["effects"]):
            raise ValueError(f"{rank}: terrain alternate missing")
        ranges.append(repoe_bounds)
    return {
        "contracts": [{
            "gem": GEM, "action": PRIMARY, "component": "Projectile", "cast_ms": skill["cast_time"],
            "base_crit_pct": crit, "cold_range": ranges, "scope": "first target hit by the primary projectile",
            "excluded_components": ["Explosion", "subsequent pierced targets"], "file": file,
            "first_target_only": True, "pob_sha256": hashes[file],
        }],
        "skills_sqlite_sha256": db_hash, "repoe_skills_sha256": PIN_SKILLS, "repoe_gems_sha256": PIN_GEMS,
    }


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--catalog", type=Path, required=True)
    p.add_argument("--pob-archive", type=Path, required=True)
    p.add_argument("--repoe-archive", type=Path, required=True)
    p.add_argument("--check", action="store_true")
    args = p.parse_args()
    result = json.dumps(export(args.catalog, args.pob_archive, args.repoe_archive),
                        sort_keys=True, separators=(",", ":")) + "\n"
    if args.check:
        if result != OUT.read_text():
            raise SystemExit("Pinned primary projectile evidence differs")
    else:
        OUT.write_text(result)
    print("Ordinary Frostbolt primary projectile: 40 exact matching rank rows")


if __name__ == "__main__":
    main()
