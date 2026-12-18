#!/usr/bin/env python3
"""Replay ordinary Herald gem statsets against pinned RePoE, PoB and native rows."""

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
OUT = ROOT / "crates/calc/src/herald-data.json"
NAMES = ("Ash", "Blood", "Ice", "Plague", "Thunder")
CONSTANTS = {
    "Ash": (0, "herald_of_ash_overkill_threshold_%", 20),
    "Blood": (
        1,
        "skill_herald_bleeding_enemies_explode_for_%_blood_loss_as_unscalable_physical_damage",
        15,
    ),
    "Ice": (1, "active_skill_base_physical_damage_%_to_convert_to_cold", 100),
    "Thunder": (1, "active_skill_base_physical_damage_%_to_convert_to_lightning", 100),
}
ACTIONS = ("OnKill", "Explosion", "OnKill", "", "OnKill")
FIELDS = (
    ((1, "herald_of_ash_%_overkill_damage_as_fire_attack_damage", None),),
    (
        (1, "main_hand_weapon_minimum_physical_damage", None),
        (1, "main_hand_weapon_maximum_physical_damage", None),
        (0, "herald_of_blood_bleeding_effect_granted_+%", None),
    ),
    ((1, "damage_multiplier", "baseMultiplier"),),
    (
        (0, "herald_of_agony_poison_spread_on_kill_radius_base_magnitude_to_grant", None),
        (0, "hinder_chance_%_on_spreading_poioson", None),
    ),
    ((1, "damage_multiplier", "baseMultiplier"), (0, "herald_of_thunder_storm_max_hits", None)),
)


def export(catalog: Path, pob: Path, repoe: Path) -> dict:
    src_actions, hashes = po_actions(pob)
    with tarfile.open(repoe, "r:gz") as src:
        bs = read_member(src, "rep-skills.min.json")
        bg = read_member(src, "rep-skill_gems.min.json")
    if (hashlib.sha256(bs).hexdigest(), hashlib.sha256(bg).hexdigest()) != (PIN_SKILLS, PIN_GEMS):
        raise ValueError("Unexpected RePoE pin")
    skills, gems = json.loads(bs), json.loads(bg)
    db_path = catalog / "skill-gems.sqlite"
    db_hash = hashlib.sha256(db_path.read_bytes()).hexdigest()
    if db_hash != json.loads((catalog / "manifest.json").read_text())["files"][db_path.name]:
        raise ValueError("Unexpected native database pin")
    with sqlite3.connect(db_path.resolve().as_uri() + "?mode=ro&immutable=1", uri=True) as db:
        return {
            "repoe_skills_sha256": PIN_SKILLS,
            "repoe_gems_sha256": PIN_GEMS,
            "skill_db_sha256": db_hash,
            "profiles": [
                profile(db, src_actions, hashes, skills, gems, kind, child, fields)
                for kind, child, fields in zip(NAMES, ACTIONS, FIELDS, strict=True)
            ],
        }


def profile(db, src_actions, hashes, skills, gems, kind, child, fields) -> dict:
    stem = f"HeraldOf{kind}"
    owner = stem + "Player"
    effect = stem + child + "Player"
    gem, = [
        k for k, v in gems.items() if k.endswith("/SkillGem" + stem) and v["grants_skills"] == [owner]
    ]
    users = db.execute(
        """
        SELECT DISTINCT e.id FROM entries AS e, json_each(e.detail_json, '$.effects') AS action
        WHERE json_extract(action.value, '$.id') = ? ORDER BY e.id
        """,
        (owner,),
    ).fetchall()
    if users != [(gem,)]:
        raise ValueError(f"{kind}: owner appears on multiple native skill records: {users!r}")
    detail, = db.execute("SELECT detail_json FROM entries WHERE id=?", (gem,)).fetchone()
    detail = json.loads(detail)
    action, = detail["effects"]
    if detail["state"] != "released" or action["id"] != owner or action["static"]["reservations"]["spirit"] != 30:
        raise ValueError(f"{kind}: invalid native skill")
    rs = skills[owner]["stat_sets"]
    if [v["id"] for v in rs] != ([owner, effect] if child else [owner]):
        raise ValueError(f"{kind}: broken effect ownership")
    file, lua = src_actions[owner]
    table = direct_table(lua, 1, "statSets")
    parts = re.split(r"^\t\t\[\d+\] = \{", table, flags=re.MULTILINE)[1:]
    if len(parts) != len(rs) or '"base_deal_no_damage"' not in parts[0]:
        raise ValueError(f"{kind}: ambiguous buff/effect split")
    always = action.get("always", [])
    const = CONSTANTS.get(kind)
    if const:
        idx, key, val = const
        meta, = [v for v in rs[idx]["static"]["stats"] if v["id"] == key]
        if meta["value"] != val or f'"{key}"' not in parts[idx]:
            raise ValueError(f"{kind}: constant mismatch")
        if not any(f"{val}%" in line for line in always):
            raise ValueError(f"{kind}: native coefficient missing")
    rows = []
    for rank in range(1, 41):
        values = [value(rs, parts, rank, *field) for field in fields]
        native = action.get("levels", {}).get(str(rank), {}).get("effects", [])
        lines = [line for part in native for line in part["lines"]]
        expected = native_anchors(kind, values)
        if not all(any(phrase in line for line in lines) for phrase in expected):
            raise ValueError(f"{kind}/{rank}: contradictory native level detail {lines!r}")
        rows.append({"values": values, "native": native})
    return {"kind": kind, "gem": gem, "owner": owner, "effect": effect, "always": always,
            "rows": rows, "tier": detail["tier"], "cutting": detail["cutting"],
            "pob_file": file, "pob_sha256": hashes[file]}


def native_anchors(kind: str, values: list[int]) -> list[str]:
    """The native bridge retains text but omits Ice and Thunder weapon coefficients."""
    if kind == "Ash":
        return [f"{values[0]}% of\nOverkill damage"]
    if kind == "Blood":
        return [f"{values[0]} to {values[1]} base Physical Damage",
                f"{values[2]}% increased Magnitude of Bleeding"]
    if kind == "Plague":
        radius = f"{values[0] / 10:g}"
        return [f"within {radius} metre", f"{values[1]}% chance to Hinder"]
    if kind == "Thunder":
        return [f"next {values[1]} Attack Hit"]
    return []


def value(rs, parts, rank: int, idx: int, stat: str, multiplier: str | None) -> int:
    row = rs[idx]["per_level"][str(rank)]
    levels = direct_table(parts[idx], 3, "levels")
    match = re.search(rf"\[{rank}\] = \{{ (.*) \}},", levels)
    if match is None:
        raise ValueError(f"Unmatched Lua rank {rank}: {stat}")
    lua_row = match[1]
    if multiplier:
        coefficient = re.search(rf"\b{multiplier} = ([\d.]+),", lua_row)
        if coefficient is None:
            raise ValueError(f"Missing effectiveness {rank}")
        repo = row[stat]
        pob = round(float(coefficient[1]) * 100)
    else:
        entries = rs[idx]["static"]["stats"]
        stat_idx, = [i for i, v in enumerate(entries) if v["id"] == stat]
        # PoB's positional levels contain only the non-constant, non-implicit stats.
        positional = sum(e["type"] not in ("constant", "implicit") for e in entries[:stat_idx])
        repo = row["stats"][stat_idx]["value"]
        pob = int(lua_row.split(", ")[positional])
    if pob != repo:
        raise ValueError(f"Source mismatch {rs[idx]['id']} / {rank} / {stat}: {pob} != {repo}")
    return repo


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
            raise SystemExit("Pinned Herald evidence differs")
    else:
        OUT.write_text(result)
    print("Five Herald profiles × 40 ranks checked against pinned sources")


if __name__ == "__main__":
    main()
