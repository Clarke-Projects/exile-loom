#!/usr/bin/env python3
"""Verify the exact ordinary Freeze/Shock Meta energy rows from pinned sources."""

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
OUT = ROOT / "crates/calc/src/meta-event-data.json"
GEMS = (
    ("Metadata/Items/Gems/SkillGemCastOnElementalAilment", "MetaCastOnElementalAilmentPlayer",
     "SupportMetaCastOnElementalAilmentPlayer", "cast_on", None),
    ("Metadata/Items/Gem/SkillGemElementalInvocation", "MetaElementalInvocationPlayer",
     "SupportElementalInvocationPlayer", "elemental_invocation", 500),
)


def export(catalog: Path, pob: Path, repoe: Path) -> dict:
    actions, hashes = po_actions(pob)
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
    profiles = {}
    with sqlite3.connect(db_path.resolve().as_uri() + "?mode=ro&immutable=1", uri=True) as db:
        for gem, owner, role, prefix, cap in GEMS:
            if gems[gem]["grants_skills"] != [owner, role]:
                raise ValueError(f"{gem}: wrong action ownership")
            payload, = db.execute("SELECT detail_json FROM entries WHERE id=?", (gem,)).fetchone()
            detail = json.loads(payload)
            native, support = detail["effects"]
            if detail["state"] != "released" or native["id"] != owner or support["id"] != role:
                raise ValueError(f"{gem}: wrong native linkage")
            file, lua = actions[owner]
            statset, = skills[owner]["stat_sets"]
            source = {s["id"]: s for s in statset["static"]["stats"]}
            for ailment, rate in [("freeze", 1000), ("shock", 100)]:
                # The Cast on Ailment stats use cast_on_<ailment>; Invocation places the ailment last.
                start = f"{prefix}_{ailment}" if cap is None else prefix
                key = f"{start}_gain_X_centienergy_per_monster_power_on_{ailment}"
                if source[key]["value"] != rate or not re.search(rf'"{key}", {rate} \}}', lua):
                    raise ValueError(f"{gem}: inconsistent {ailment} rate")
                phrase = f"Gains {rate // 100} Energy per Power of enemies you {ailment.title()} with\nHits from Skills"
                if phrase not in native["always"]:
                    raise ValueError(f"{gem}: incompatible native event ownership")
            cap_key = "generic_ongoing_trigger_maximum_energy"
            auto_key = "generic_ongoing_trigger_triggers_at_maximum_energy"
            mode = "Triggers all Socketed Spells and loses all Energy on reaching maximum Energy" if cap is None else f"Maximum Energy is {cap}"
            if mode not in native["always"] or (cap is None and (auto_key not in source or f'"{auto_key}"' not in lua)):
                raise ValueError(f"{gem}: incompatible trigger mode")
            if cap is not None and (source[cap_key]["value"] != cap or not re.search(rf'"{cap_key}", {cap} \}}', lua)):
                raise ValueError(f"{gem}: incompatible charge cap")
            field, = [i for i, s in enumerate(statset["static"]["stats"]) if s["id"] == "energy_generated_+%"]
            sets = direct_table(lua, 1, "statSets")
            lua_ranks = {
                k: int(v)
                for k, v in re.findall(r"\[(\d+)\] = \{ (\d+), statInterpolation", sets)
            }
            rows = []
            for rank in map(str, range(1, 41)):
                rate = statset["per_level"][rank]["stats"][field]["value"]
                lines = [text for p in native["levels"].get(rank, {}).get("effects", []) for text in p["lines"]]
                if lua_ranks[rank] != rate or lines != ([f"{rate}% increased Energy gained"] if rate else []):
                    raise ValueError(f"{gem} rank {rank}: inconsistent energy increase")
                rows.append(rate)
            profiles[gem] = {"owner": owner, "support": role, "cap": cap, "always": native["always"],
                             "ranks": rows, "pob_file": file, "pob_sha256": hashes[file]}
    return {"skill_db_sha256": db_hash, "profiles": profiles}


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
            raise SystemExit("Pinned Meta evidence differs")
    else:
        OUT.write_text(result)
    print("Freeze/Shock: 2 Meta skills × 40 ranks verified against pinned sources")


if __name__ == "__main__":
    main()
