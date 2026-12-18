#!/usr/bin/env python3
"""Replay exact summon/command actor chains and independently matching damage."""
import argparse
import hashlib
import json
import re
import tarfile
from pathlib import Path

from export_minion_basic_hits import PINS, block, names
from source_archive import read_member

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "crates/calc/src/minion-command-data.json"
ACTORS = ROOT / "docs/evidence/minion-command-actor-links.json"
ACTORS_SHA = "13bbba27a0bd57f7014b4760f72d61eff85db9e903f27667b8a26c8d8fa17b98"
SUMMON = "SummonSkeletalSnipersPlayer"
WRAPPER = "CommandSkeletalSniperPlayer"
ACTOR = "RaisedSkeletonSniper"
IMPACT = "GasShotSkeletonSniperMinion"
IDS = ("Metadata/Items/Gems/SkillGemSkeletalSniper", "Metadata/Items/Gems/SkillGemSkeletalWarrior")
REPOE_PINS = {
    "rep-skills.min.json": "39ca1cded54ea2d097faceb079451169d8ddfdbcd13c4f19d9a7c81806ad267b",
    "rep-skill_gems.min.json": "f123f38a9aad62c1836d90b57a8b0290ff047dd8169fca370e5a7618d936f1a8",
}


def source(raw: bytes, sha: str, member: str) -> str:
    if hashlib.sha256(raw).hexdigest() != sha:
        raise ValueError(f"Unexpected source SHA-256: {member}")
    return raw.decode("utf-8")


def actor_links(path: Path) -> dict[str, list[str]]:
    """Read the reviewed two-actor extract, not a substitute for raw Lua."""
    actor_proof = json.loads(source(path.read_bytes(), ACTORS_SHA, path.name))
    if actor_proof["schema"] != 1 or actor_proof["raw_sha256"] != PINS["Minions.lua"]:
        raise ValueError("Unexpected reviewed actor links provenance")
    return actor_proof["skill_lists"]


def export(repoe: Path, pob_dir: Path | None, pob_archive: Path | None) -> dict:
    actors = actor_links(ACTORS)
    if pob_dir:
        src = {file: source((pob_dir / file).read_bytes(), PINS[file], file)
            for file in ("act_int.lua", "minion.lua", "Minions.lua")}
        for actor, skills_for_actor in actors.items():
            if names(block(src["Minions.lua"], "minions", actor), "skillList") != skills_for_actor:
                raise ValueError(f"Reviewed actor list differs from full source: {actor}")
    elif pob_archive:
        with tarfile.open(pob_archive, "r:gz") as archive:
            src = {file: source(read_member(archive, f"pob/src/Data/Skills/{file}"), PINS[file], file)
                for file in ("act_int.lua", "minion.lua")}
    else:
        raise ValueError("Provide the original files or the established PoB skills archive")

    with tarfile.open(repoe, "r:gz") as repoe_sources:
        raws = {}
        for file, pin in REPOE_PINS.items():
            raw = read_member(repoe_sources, file)
            if hashlib.sha256(raw).hexdigest() != pin:
                raise ValueError(f"Unexpected RePoE source pin: {file}")
            raws[file] = json.loads(raw)
    skills = raws["rep-skills.min.json"]
    gems = raws["rep-skill_gems.min.json"]
    if any(gems[g]["grants_skills"] != [SUMMON, WRAPPER] or
           gems[g]["base_item"]["release_state"] != "released" for g in IDS):
        raise ValueError("Unexpected summon and command grants")
    actions = skills[WRAPPER]["stat_sets"][0]["static"]["stats"]
    if not {"base_deal_no_damage", "skill_is_command"} <= {x["id"] for x in actions}:
        raise ValueError("The wrapper must issue a command, not deal its own hit")
    child = skills[IMPACT]
    statset = child["stat_sets"][0]
    if (statset["id"] != IMPACT or statset["label"][0] != "Impact"
        or not {"Attack", "Hit", "RangedAttack"} <= set(child["active_skill"]["types"])
        or any("convert_to" in x["id"] for x in statset["static"]["stats"])
        or "is_commandable_skill" not in {x["id"] for x in statset["static"]["stats"]}
        or any(v.get("damage_multiplier") for v in statset["per_level"].values())):
        raise ValueError("Unexpected Gas Arrow Impact definition")
    if names(block(src["act_int.lua"], "skills", SUMMON), "minionList") != [ACTOR]:
        raise ValueError("Unexpected summon-to-actor ownership")
    if IMPACT not in actors[ACTOR]:
        raise ValueError("Unexpected actor-to-command ownership")
    pob_child = block(src["minion.lua"], "skills", IMPACT)
    coeff = re.search(r"baseMultiplier = (\d+\.\d+),", pob_child.split("statSets", 1)[0])
    if not coeff or float(coeff[1]) * 100 != statset["static"]["damage_multiplier"]:
        raise ValueError("PoB and RePoE Impact coefficients disagree")
    brute_summon = "SummonSkeletalBrutesPlayer"
    brute_wrapper = "CommandSkeletalBrutesPlayer"
    brute_actor = "RaisedSkeletonBrute"
    brute_child = "ShatteringRoarSkeletalBruteMinion"
    brute_gem = "Metadata/Items/Gems/SkillGemSkeletalBrute"
    if (gems[brute_gem]["grants_skills"] != [brute_summon, brute_wrapper]
        or gems[brute_gem]["base_item"]["release_state"] != "released"
        or not {"base_deal_no_damage", "skill_is_command"} <= {
            x["id"] for x in skills[brute_wrapper]["stat_sets"][0]["static"]["stats"]
        }):
        raise ValueError("Unexpected Brute command wrapper")
    summon = block(src["act_int.lua"], "skills", brute_summon)
    brute = skills[brute_child]
    [brute_set] = brute["stat_sets"]
    pob_brute = block(src["minion.lua"], "skills", brute_child)
    actual_stats = [x["id"] for x in brute_set["static"]["stats"]]
    if (names(summon, "minionList") != [brute_actor]
        or brute_child not in actors[brute_actor]
        or not {"Warcry", "Hit", "Cold", "Cooldown", "SkillConsumesFreeze"} <= set(brute["active_skill"]["types"])
        or actual_stats[:2] != ["secondary_minimum_base_cold_damage", "secondary_maximum_base_cold_damage"]
        or "is_commandable_skill" not in actual_stats
        or brute_set["id"] != brute_child
        or "castTime = 1," not in pob_brute
        or "cooldown = 3," not in pob_brute
        or "storedUses = 1," not in pob_brute
        or brute["cast_time"] != 1000
        or brute["static"]["cooldown"] != 3000
        or brute["static"]["stored_uses"] != 1):
        raise ValueError("Unexpected Brute actor, frozen target condition, or action timing")
    actor_levels = dict(re.findall(r"\[(\d+)\] = \{ actorLevel = ([\d.]+), \}", summon))
    brute_levels = {rank: (int(low), int(high), actor_level) for rank, low, high, actor_level in
        re.findall(r"\[(\d+)\] = \{ (\d+), (\d+), statInterpolation = \{ 1, 1, \}, actorLevel = ([\d.]+), \}", pob_brute)}
    expected_ranks = {str(n) for n in range(1, 41)}
    if not expected_ranks <= actor_levels.keys() or not expected_ranks <= brute_levels.keys():
        raise ValueError("Missing PoB exact actor rank")
    curve = {}
    for n in range(1, 41):
        rank = str(n)
        lo, hi, actor_level = brute_levels[rank]
        raw_lo, raw_hi = (v["value"] for v in brute_set["per_level"][rank]["stats"][:2])
        if (lo, hi) != (raw_lo, raw_hi) or actor_level != actor_levels[rank] or not 0 < lo <= hi:
            raise ValueError(f"Brute damage or actor rank disagreement at {rank}")
        curve[rank] = [lo, hi]
    return {"schema": 2, "rows": [{
        "ids": IDS, "summon": SUMMON, "command": WRAPPER, "actor": ACTOR, "child": IMPACT,
        "display": "Gas Arrow", "part": "Impact", "element": "Physical",
        "coefficient_percent": statset["static"]["damage_multiplier"],
        "condition": "if one arrow lands",
        "note": "The command has no hit of its own. This is one landed arrow impact only; gas poison, cloud detonation, crit, supports and encounter rate are not modeled.",
    }, {
        "ids": [brute_gem], "summon": brute_summon, "command": brute_wrapper,
        "actor": brute_actor, "child": brute_child, "display": "Shattering Roar",
        "part": "Frozen explosion", "element": "Cold", "exact_range": curve,
        "condition": "per explosion from consuming Freeze on one frozen target",
        "listed_ms": brute["cast_time"], "cooldown_ms": brute["static"]["cooldown"],
        "stored_uses": brute["static"]["stored_uses"],
        "note": "The player wrapper and Warcry have no unconditional damage here. One explosion requires consuming Freeze on a frozen enemy or ally; target count, overlap, encounter frequency, crit and modifiers are not inferred.",
    }], "pob_sha256": {file: PINS[file] for file in ("act_int.lua", "minion.lua", "Minions.lua")}, "repoe_sha256": REPOE_PINS}



def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    pob = p.add_mutually_exclusive_group(required=True)
    pob.add_argument("--pob-dir", type=Path)
    pob.add_argument("--pob-archive", type=Path)
    p.add_argument("--repoe-archive", type=Path, required=True)
    p.add_argument("--check", action="store_true")
    args = p.parse_args()
    text = json.dumps(export(args.repoe_archive, args.pob_dir, args.pob_archive), sort_keys=True, separators=(",", ":")) + "\n"
    if args.check:
        if OUT.read_text(encoding="utf-8") != text:
            raise SystemExit("Pinned minion command evidence differs")
    else:
        OUT.write_text(text, encoding="utf-8")
    if args.pob_archive:
        print("Actor skill lists: reviewed provenance extract (not a full Minions.lua replay).")
    else:
        print("Actor skill lists: independently matched to full pinned Minions.lua.")
    print("Sniper Gas Arrow 80% impact; Brute Shattering Roar 40 exact Cold ranks and child timing.")


if __name__ == "__main__":
    main()
