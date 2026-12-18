#!/usr/bin/env python3
"""Replay one-source scheduled hit contracts against pinned raw and native inputs."""

import argparse
import hashlib
import json
import re
import tarfile
from contextlib import closing
from pathlib import Path

from export_secondary_triggers import PIN_GEMS, PIN_SKILLS
from export_weapon_attack_curves import direct_table, po_actions
from source_archive import read_member
from verify_timed_dot import catalog_row, connect

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "crates/calc/src/scheduled-hit-data.json"
POB_FILE = "pob/src/Data/Skills/act_int.lua"
POB_SHA = "3b56617bca91bb4b656bd8db25e9ed1bdd53cc8828cf2c8cfe214b06b0f5c666"
COMMON = {"Spell", "Hit", "Duration", "Sustained", "Lightning"}
DAMAGE = re.compile(r"Deals (\d+) to (\d+) Lightning Damage")
RULES = [
    (
        "OrbOfStormsPlayer", "OrbOfStorms", "PassiveOrb",
        "orb_of_storms_base_bolt_frequency_ms",
        "Fires a bolt every 4 seconds, and when you\ncast a Spell near the Orb",
        ["OrbOfStormsPlayer"], {"Orb", "Chains", "Limit"},
    ),
    (
        "BallLightningPlayer", "BallLightning", "MovingBall",
        "ball_lightning_base_hit_frequency_ms", "Hits enemies in range every 0.2 seconds",
        ["BallLightningPlayer", "BallLightningInfusedExplosionPlayer", "BallLightningIgnitedGround"],
        {"Projectile", "ConsumesInfusion"},
    ),
]


def fail_unless(ok: bool, why: str) -> None:
    if not ok:
        raise ValueError(f"Unverified scheduled-hit source: {why}")


def export(catalog: Path, pob: Path, repoe: Path) -> dict:
    src, hashes = po_actions(pob)
    fail_unless(hashes[POB_FILE] == POB_SHA, POB_FILE)
    with tarfile.open(repoe, "r:gz") as archive:
        skill_bytes = read_member(archive, "rep-skills.min.json")
        gem_bytes = read_member(archive, "rep-skill_gems.min.json")
    fail_unless(hashlib.sha256(skill_bytes).hexdigest() == PIN_SKILLS
                and hashlib.sha256(gem_bytes).hexdigest() == PIN_GEMS, "RePoE inputs")
    skills, gems = json.loads(skill_bytes), json.loads(gem_bytes)
    result: dict[str, dict] = {}
    with closing(connect(catalog, "skill-gems.sqlite")) as db:
        for action, short, condition, stat, line, set_ids, expected in RULES:
            gem = f"Metadata/Items/Gems/SkillGem{short}"
            native = catalog_row(db, gem)
            effect, = native["effects"]
            src_skill = skills[action]
            active = src_skill["active_skill"]
            file, lua = src[action]
            fail_unless(file == POB_FILE and native["state"] == "released" and bool(native["cutting"])
                        and gems[gem]["grants_skills"] == [action] and effect["id"] == action
                        and active["is_manually_casted"] and not active["is_skill_totem"]
                        and set(active["types"]) == set(effect["types"])
                        and COMMON | expected <= set(effect["types"]) and line in effect["always"],
                        f"{action}: actor, component or schedule")
            sets = src_skill["stat_sets"]
            fail_unless([s["id"] for s in sets] == set_ids, f"{action}: alternate sets")
            part = sets[0]
            static = part["static"]
            period, = [v["value"] for v in static["stats"] if v["id"] == stat and v["type"] == "constant"]
            crit = static["crit_chance"] / 100
            cast = re.search(r"^\tcastTime = ([\d.]+),", lua, flags=re.MULTILINE)
            fail_unless(cast is not None, f"{action}: creation cast")
            assert cast is not None
            fail_unless(float(cast[1]) * 1000 == src_skill["cast_time"] == effect["castMs"]
                        and effect["castMs"] != period and crit > 0, f"{action}: cast/period/crit")
            limits: dict[str, int] | None = None
            if condition == "PassiveOrb":
                fail_unless(all(x in effect["always"] for x in ("Orb duration is 12 seconds",
                    "Limit 1 Orb of Storms", "Orb expires after firing 6 bolts"))
                    and "nearby enemies" in active["description"], f"{action}: expiry/selection")
                stat_ids = {"base_lifetime_ms": "base_skill_effect_duration",
                            "max_sources": "orb_of_storms_base_maximum_number_of_orbs",
                            "total_bolts": "orb_of_storms_maximum_number_of_hits"}
                limits = {}
                for key, raw_id in stat_ids.items():
                    amount, = [v["value"] for v in static["stats"]
                               if v["id"] == raw_id and v["type"] == "constant"]
                    fail_unless(f'{{ "{raw_id}", {amount} }}' in lua, f"{action}: limit {raw_id}")
                    limits[key] = amount
                fail_unless(limits == {"base_lifetime_ms": 12000, "max_sources": 1, "total_bolts": 6},
                            f"{action}: base lifetime or shared caps")

            else:
                fail_unless("itself does not [Hit]" in active["description"]
                            and "repeatedly discharges" in active["description"],
                            f"{action}: incidental projectile excluded")
            lua_sets = re.split(r"^\t\t\[\d+\] = \{", direct_table(lua, 1, "statSets"),
                                flags=re.MULTILINE)[1:]
            fail_unless(len(lua_sets) == len(sets) and f'{{ "{stat}", {period} }}' in lua_sets[0],
                        f"{action}: exact PoB source period")
            act_ranks = direct_table(lua, 1, "levels")
            hit_ranks = direct_table(lua_sets[0], 3, "levels")
            rows: list[list[int]] = []
            for rank in map(str, range(1, 41)):
                row = effect["levels"][rank]
                first, = [v for v in row["effects"] if v["set"] == action]
                tooltip, = [m for x in first["lines"] if (m := DAMAGE.fullmatch(x))]
                root = re.search(rf"\[{rank}\] = \{{ ([^\n]*)\}},", act_ranks)
                hit = re.search(rf"\[{rank}\] = \{{ (\d+), (\d+), ", hit_ranks)
                fail_unless(root is not None and hit is not None, f"{action} rank {rank}: PoB entries")
                assert hit is not None and root is not None
                raw = [v["value"] for v in part["per_level"][rank]["stats"][:2]]
                fail_unless(raw == list(map(int, hit.groups())) == list(map(int, tooltip.groups()))
                           and f"critChance = {crit:g}," in root[1]
                           and not re.search(r"cooldown|storedUses", root[1])
                           and "cooldown" not in row and "storedUses" not in row,
                           f"{action} rank {rank}: hit/crit/timing")
                rows.append(raw)
            result[gem] = {"action": action, "component": action, "condition": condition,
                           "period_ms": period, "period_line": line, "cast_ms": effect["castMs"],
                           "crit": crit, "ranks": rows, "limits": limits}
    return {"schema": 1, "repoe_gems_sha256": PIN_GEMS, "repoe_skills_sha256": PIN_SKILLS,
            "pob_act_int_sha256": POB_SHA, "contracts": result}


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--catalog", type=Path, required=True)
    p.add_argument("--pob-archive", type=Path, required=True)
    p.add_argument("--repoe-archive", type=Path, required=True)
    p.add_argument("--check", action="store_true")
    args = p.parse_args()
    data = json.dumps(export(args.catalog, args.pob_archive, args.repoe_archive),
                      sort_keys=True, separators=(",", ":")) + "\n"
    if args.check:
        fail_unless(OUT.read_text() == data, "shipped contract differs")
    else:
        OUT.write_text(data)
    print("Scheduled hits: 2 exact source contracts, 80 independently verified rank rows.")


if __name__ == "__main__":
    main()
