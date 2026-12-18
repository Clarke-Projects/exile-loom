#!/usr/bin/env python3
"""Replay the exact Sniper command chain and independently matching impact coefficient."""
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
SUMMON = "SummonSkeletalSnipersPlayer"
WRAPPER = "CommandSkeletalSniperPlayer"
ACTOR = "RaisedSkeletonSniper"
IMPACT = "GasShotSkeletonSniperMinion"
IDS = ("Metadata/Items/Gems/SkillGemSkeletalSniper", "Metadata/Items/Gems/SkillGemSkeletalWarrior")
REPOE_PINS = {
    "rep-skills.min.json": "39ca1cded54ea2d097faceb079451169d8ddfdbcd13c4f19d9a7c81806ad267b",
    "rep-skill_gems.min.json": "f123f38a9aad62c1836d90b57a8b0290ff047dd8169fca370e5a7618d936f1a8",
}


def source(path: Path, sha: str) -> str:
    raw = path.read_bytes()
    if hashlib.sha256(raw).hexdigest() != sha:
        raise ValueError(f"Unexpected source SHA-256: {path.name}")
    return raw.decode("utf-8")


def export(pob_dir: Path, repoe: Path) -> dict:
    with tarfile.open(repoe, "r:gz") as src:
        raws = {}
        for file, pin in REPOE_PINS.items():
            raw = read_member(src, file)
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
    src = {file: source(pob_dir / file, PINS[file]) for file in ("act_int.lua", "minion.lua", "Minions.lua")}
    if names(block(src["act_int.lua"], "skills", SUMMON), "minionList") != [ACTOR]:
        raise ValueError("Unexpected summon-to-actor ownership")
    if IMPACT not in names(block(src["Minions.lua"], "minions", ACTOR), "skillList"):
        raise ValueError("Unexpected actor-to-command ownership")
    pob_child = block(src["minion.lua"], "skills", IMPACT)
    coeff = re.search(r"baseMultiplier = (\d+\.\d+),", pob_child.split("statSets", 1)[0])
    if not coeff or float(coeff[1]) * 100 != statset["static"]["damage_multiplier"]:
        raise ValueError("PoB and RePoE Impact coefficients disagree")
    return {"schema": 1, "rows": [{
        "ids": IDS, "summon": SUMMON, "command": WRAPPER, "actor": ACTOR, "child": IMPACT,
        "display": "Gas Arrow", "part": "Impact", "element": "Physical",
        "coefficient_percent": statset["static"]["damage_multiplier"],
    }], "pob_sha256": {file: PINS[file] for file in src}, "repoe_sha256": REPOE_PINS}


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--pob-dir", type=Path, required=True)
    p.add_argument("--repoe-archive", type=Path, required=True)
    p.add_argument("--check", action="store_true")
    args = p.parse_args()
    text = json.dumps(export(args.pob_dir, args.repoe_archive), sort_keys=True, separators=(",", ":")) + "\n"
    if args.check:
        if OUT.read_text(encoding="utf-8") != text:
            raise SystemExit("Pinned minion command evidence differs")
    else:
        OUT.write_text(text, encoding="utf-8")
    print("Skeletal Sniper: exact summon, wrapper, actor, Gas Arrow Impact (80% Physical base).")


if __name__ == "__main__":
    main()
