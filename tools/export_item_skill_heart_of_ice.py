#!/usr/bin/env python3
"""Replay Heart of Ice owner, aura semantics and exact native rank evidence."""
import argparse
import hashlib
import json
import re
import tarfile
from pathlib import Path

from export_minion_basic_hits import PINS, block
from source_archive import read_member

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "crates/calc/src/item-grant-heart-of-ice.json"
ITEM = "Metadata/Items/Weapons/OneHandWeapons/Sceptres/FourSceptre8"
GEM = "Metadata/Items/Gem/SkillGemHeartOfIce"
ACTION = "HeartOfIcePlayer"
POB = {
    "act_int.lua": PINS["act_int.lua"],
    "sceptre.lua": "dd16f8ceed5cc0b7eaa164caeef5c2298dee1d6ddecc4da769c0e16b88ed0340",
}
REPOE = {
    "rep-base_items.json": "8116f0177c49cf6bf657fc416bdabb3bba43ee2e34efdacf546ef2e247012475",
    "rep-skills.min.json": "39ca1cded54ea2d097faceb079451169d8ddfdbcd13c4f19d9a7c81806ad267b",
    "rep-skill_gems.min.json": "f123f38a9aad62c1836d90b57a8b0290ff047dd8169fca370e5a7618d936f1a8",
}


def pinned(raw: bytes, digest: str, member: str) -> bytes:
    if hashlib.sha256(raw).hexdigest() != digest:
        raise ValueError(f"Unexpected source SHA-256: {member}")
    return raw


def export(repoe: Path, pob_dir: Path | None, skills_archive: Path | None, gear_archive: Path | None) -> dict:
    if pob_dir:
        src = {name: pinned((pob_dir / name).read_bytes(), sha, name).decode()
            for name, sha in POB.items()}
    elif skills_archive and gear_archive:
        inputs = {
            "act_int.lua": (skills_archive, "pob/src/Data/Skills/act_int.lua"),
            "sceptre.lua": (gear_archive, "pob/src/Data/Bases/sceptre.lua"),
        }
        src = {}
        for file, (path, member) in inputs.items():
            with tarfile.open(path, "r:gz") as archive:
                src[file] = pinned(read_member(archive, member), POB[file], member).decode()
    else:
        raise ValueError("Provide both established PoB archives or the reviewed raw files")
    with tarfile.open(repoe, "r:gz") as archive:
        bases, skills, gems = [
            json.loads(pinned(read_member(archive, member), sha, member))
            for member, sha in REPOE.items()
        ]
    row = bases[ITEM]
    gem = gems[GEM]
    active = skills[ACTION]
    [data] = active["stat_sets"]
    art = block(src["act_int.lua"], "skills", ACTION)
    base = block(src["sceptre.lua"], "itemBases", ITEM)
    types = set(active["active_skill"]["types"])
    keys = [x["id"] for x in data["static"]["stats"]]
    if (row["release_state"] != "released" or row["name"] != "Clasped Sceptre"
        or row["skills_granted"] != [GEM] or gem["grants_skills"] != [ACTION]
        or "fromItem = true," not in art
        or "Grants Skill: Level (1-20) Heart of Ice" not in base
        or data["id"] != ACTION
        or not {"Aura", "AffectsPresence", "OngoingSkill", "Cold"} <= types
        or "Hit" in types
        or not {"skill_chill_magnitude_is_aura_magnitude", "enemies_in_presence_freeze_threshold_+%_final"} <= set(keys)):
        raise ValueError("Heart of Ice ownership or aura semantics changed")
    by_rank = {rank: [int(lo), int(hi), int(threshold)]
        for rank, lo, hi, threshold in
        re.findall(r"\[(\d+)\] = \{ (\d+), (\d+), (-\d+), statInterpolation = \{ 1, 1, 1, \}, actorLevel =", art)}
    ranks = {}
    wanted = [
        "spell_minimum_base_cold_damage",
        "spell_maximum_base_cold_damage",
        "enemies_in_presence_freeze_threshold_+%_final",
    ]
    for rank in map(str, range(1, 41)):
        exact = [data["per_level"][rank]["stats"][keys.index(key)]["value"] for key in wanted]
        if by_rank.get(rank) != exact:
            raise ValueError(f"Heart of Ice source rank disagreement: {rank}")
        ranks[rank] = exact
    return {"schema": 1, "item": ITEM, "gem": GEM, "action": ACTION,
        "ranks": ranks, "pob_sha256": POB, "repoe_sha256": REPOE}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    pob = parser.add_mutually_exclusive_group(required=True)
    pob.add_argument("--pob-dir", type=Path)
    pob.add_argument("--pob-archive", type=Path)
    parser.add_argument("--pob-gear-archive", type=Path)
    parser.add_argument("--repoe-archive", type=Path, required=True)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    encoded = json.dumps(export(args.repoe_archive, args.pob_dir, args.pob_archive, args.pob_gear_archive),
        sort_keys=True, separators=(",", ":")) + "\n"
    if args.check:
        if OUT.read_text() != encoded:
            raise SystemExit("Pinned item-grant evidence differs")
    else:
        OUT.write_text(encoded)
    print("Clasped Sceptre → Heart of Ice: exact non-hit aura evidence at 40 source ranks.")


if __name__ == "__main__":
    main()
