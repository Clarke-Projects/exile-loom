#!/usr/bin/env python3
"""Replay ordinary uninfused hit components against exact pinned sources."""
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
OUT = ROOT / "crates/calc/src/uninfused-hit-data.json"
POB_FILE = "pob/src/Data/Skills/act_int.lua"
POB_SHA = "3b56617bca91bb4b656bd8db25e9ed1bdd53cc8828cf2c8cfe214b06b0f5c666"
RULES = [
    ("Arc", "ArcPlayer", "ArcPlayer", "Arc", "Lightning", ["ArcPlayer"], ["Arc"],
     "stretches from the caster to a targeted enemy", "Uninfused Arc · initial target only"),
    ("IceNova", "IceNovaPlayer", "IceNovaPlayer", "Ice Nova", "Cold",
     ["IceNovaPlayer", "IceNovaPlayerOnFrostbolt", "IceNovaColdInfusedPlayer"], ["Ice Nova", "Cold-Infused"],
     "originate from the Frostbolt instead of you", "Uninfused Ice Nova · self-centred hit only"),
    ("Fireball", "FireballPlayer", "Projectile", "Projectile", "Fire",
     ["FireballPlayer", "FireballExplosionPlayer", "FireballSecondaryProjectilePlayer"],
     ["Projectile", "Explosion", "Firebolts"], "explodes on impact",
     "Uninfused Fireball · primary projectile hit only"),
]


def require(ok: bool, why: str) -> None:
    if not ok:
        raise ValueError(f"Unverified normal hit contract: {why}")


def export(catalog: Path, pob: Path, repoe: Path) -> dict:
    src, hashes = po_actions(pob)
    require(hashes[POB_FILE] == POB_SHA, POB_FILE)
    with tarfile.open(repoe, "r:gz") as archive:
        skill_bytes = read_member(archive, "rep-skills.min.json")
        gem_bytes = read_member(archive, "rep-skill_gems.min.json")
    require((hashlib.sha256(skill_bytes).hexdigest(), hashlib.sha256(gem_bytes).hexdigest())
            == (PIN_SKILLS, PIN_GEMS), "RePoE inputs")
    skills, gems = json.loads(skill_bytes), json.loads(gem_bytes)
    result: dict[str, dict] = {}
    with closing(connect(catalog, "skill-gems.sqlite")) as db:
        for short, action, label, po_label, element, raw_sets, po_sets, description, scope in RULES:
            path = "Gem" if short == "Fireball" else "Gems"
            gem = f"Metadata/Items/{path}/SkillGem{short}"
            native = catalog_row(db, gem)
            effect, = native["effects"]
            raw = skills[action]
            active = raw["active_skill"]
            file, lua = src[action]
            require(file == POB_FILE and native["state"] == "released" and bool(native["cutting"])
                    and gems[gem]["grants_skills"] == [action] and effect["id"] == action
                    and active["is_manually_casted"] and not active["is_skill_totem"]
                    and set(active["types"]) == set(effect["types"])
                    and {"Spell", "Hit", "ConsumesInfusion"} <= set(effect["types"])
                    and description in active["description"] and description in lua,
                    f"{action}: direct owner, infusion gate and alternate branch")
            sets = raw["stat_sets"]
            require([v["id"] for v in sets] == raw_sets, f"{action}: raw component inventory")
            lua_sets = re.split(r"^\t\t\[\d+\] = \{", direct_table(lua, 1, "statSets"),
                                flags=re.MULTILINE)[1:]
            labels = [re.search(r'label = "([^"]+)"', s) for s in lua_sets]
            require([m[1] for m in labels if m is not None] == po_sets and len(labels) == len(po_sets)
                    and po_sets[0] == po_label, f"{action}: PoB component inventory")
            first = sets[0]
            ids = [row["id"] for row in first["static"]["stats"]]
            trait = element.lower()
            require(ids[:2] == [f"spell_minimum_base_{trait}_damage", f"spell_maximum_base_{trait}_damage"],
                    f"{action}: exact damage type")
            require(f"active_skill_consumes_a_{trait}_infusion" in ids, f"{action}: infusion flag")
            crit = first["static"]["crit_chance"] / 100
            cast = re.search(r"^\tcastTime = ([\d.]+),", lua, flags=re.MULTILINE)
            require(cast is not None, f"{action}: base cast missing")
            assert cast is not None
            require(effect["castMs"] == raw["cast_time"] == float(cast[1]) * 1000 and crit > 0,
                    f"{action}: cast/crit")
            act_ranks = direct_table(lua, 1, "levels")
            hit_ranks = direct_table(lua_sets[0], 3, "levels")
            rows: list[list[int]] = []
            for rank in map(str, range(1, 41)):
                row = effect["levels"][rank]
                component, = [v for v in row["effects"] if v["set"] == label]
                text, = [m for x in component["lines"]
                         if (m := re.fullmatch(rf"Deals (\d+) to (\d+) {element} Damage", x))]
                source_hit = re.search(rf"\[{rank}\] = \{{ (\d+), (\d+), ", hit_ranks)
                action_rank = re.search(rf"\[{rank}\] = \{{ ([^\n]*)\}},", act_ranks)
                require(source_hit is not None and action_rank is not None, f"{action} rank {rank}: PoB entries")
                assert source_hit is not None and action_rank is not None
                raw_bounds = [v["value"] for v in first["per_level"][rank]["stats"][:2]]
                require(raw_bounds == list(map(int, source_hit.groups())) == list(map(int, text.groups()))
                        and f"critChance = {crit:g}," in action_rank[1]
                        and not re.search(r"cooldown|storedUses", action_rank[1])
                        and "cooldown" not in row and "storedUses" not in row,
                        f"{action} rank {rank}: hit/crit/timing")
                rows.append(raw_bounds)
            result[gem] = {"action": action, "component": label, "cast_ms": effect["castMs"],
                           "crit": crit, "element": element, "scope": scope, "ranks": rows}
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
        require(OUT.read_text() == data, "shipped normal hit contract differs")
    else:
        OUT.write_text(data)
    print("Ordinary uninfused hits: 3 exact source contracts, 120 independently verified rank rows.")


if __name__ == "__main__":
    main()
