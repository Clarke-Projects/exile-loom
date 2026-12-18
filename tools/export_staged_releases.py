#!/usr/bin/env python3
"""Replay exact Flameblast release and Volcano eruption'"'"'s staged base damage."""
import argparse
import hashlib
import json
import re
import tarfile
from pathlib import Path

from export_minion_basic_hits import PINS, block
from source_archive import read_member

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "crates/calc/src/staged-release-data.json"
POB = {
    "act_int.lua": PINS["act_int.lua"],
    "act_str.lua": "038f31f8e3b7d2d8506d742900a4aa62391d48116c259bd154703efb5f18b1ee",
}
ENGINE = {
    "CalcActiveSkill.lua": "6fbbb67e87f84b497f70211530335f1e576d4b8865d30de01bd1f8d4d8abfee1",
    "ModStore.lua": "432bcffa24f1f2a232499d0a01b5ba01fe4adc259318f19f16cdddd99afe8c62",
}
REPOE = {
    "rep-skills.min.json": "39ca1cded54ea2d097faceb079451169d8ddfdbcd13c4f19d9a7c81806ad267b",
    "rep-skill_gems.min.json": "f123f38a9aad62c1836d90b57a8b0290ff047dd8169fca370e5a7618d936f1a8",
}
ROWS = (
    ("Flameblast", "act_int.lua", "FlameblastPlayer", "FlameblastPlayer", "Release explosion",
        "charged_blast_spell_damage_+%_final_per_stack", "flameblast_maximum_stages",
        "75% more damage per Stage", "10 maximum Stages", 75, 10, 0, 250),
    ("Volcano", "act_str.lua", "VolcanoPlayer", "Eruption", "Eruption",
        "volcano_initial_explosion_damage_+%_final_per_additional_stage", "volcano_maximum_number_of_stages",
        "150% more Eruption damage per additional Stage", "Channelling ends when reaching 4 Stages",
        150, 4, 1, 800),
)


def pinned(raw: bytes, digest: str, member: str) -> bytes:
    if hashlib.sha256(raw).hexdigest() != digest:
        raise ValueError(f"Unexpected source SHA-256: {member}")
    return raw


def verify_engine(folder: Path) -> None:
    active, store = [pinned((folder / f).read_bytes(), sha, f).decode() for f, sha in ENGINE.items()]
    checks = [
        (active, '.."Stage", "BASE", m_min(limit, activeSkill.activeStageCount)'),
        (active, 'activeSkill.activeStageCount = (activeSkill.activeStageCount or 0) - 1'),
        (active, '.."StageAfterFirst", "BASE", m_min(limit - 1, activeSkill.activeStageCount)'),
        (store, "base = GetMultiplier(target, tag.var, cfg)"),
        (store, "value = value * mult + (tag.base or 0)"),
    ]
    if any(fragment not in raw for raw, fragment in checks):
        raise ValueError("PoB staged multiplier semantics changed")


def verify_worldcutter(source: str, skills: dict, gems: dict) -> None:
    gem = "Metadata/Items/Gems/SkillGemWorldcutter"
    action = "WorldcutterPlayer"
    coefficient = "world_cutter_damage_+%_final_per_additional_stage"
    maximum = "sword_slam_maximum_number_of_stages"
    snippet = block(source, "skills", action)
    header, parts = snippet.split("statSets", 1)
    strike = parts.split("[2] = {\n", 1)[0]
    primary = skills[action]["stat_sets"][0]
    attrs = {entry["id"]: entry.get("value") for entry in primary["static"]["stats"]}
    checked = json.loads((ROOT / "crates/calc/src/weapon-attack-data.json").read_text())["rows"][gem]
    ranks = {}
    for rank, line in re.findall(r"^\s*\[(\d+)\] = \{ ([^\n]+)", header, re.MULTILINE):
        if 1 <= int(rank) <= 40:
            multiplier = re.search(r"baseMultiplier = ([\d.]+)", line)
            ranks[rank] = round(float(multiplier[1]) * 100) if multiplier else 100
    if (
        gems[gem]["base_item"]["release_state"] != "released"
        or gems[gem]["grants_skills"] != [action]
        or '["Two Hand Sword"] = true' not in header
        or checked["effect_id"] != action or checked["weapon_categories"] != ["Two Hand Swords"]
        or [part["label"] for part in checked["parts"]] != ["Strike"]
        or checked["parts"][0]["converts_damage"]
        or 'label = "Strike",' not in strike
        or f'{{ "{coefficient}", 150 }}' not in strike or f'{{ "{maximum}", 3 }}' not in strike
        or attrs[coefficient] != 150 or attrs[maximum] != 3
        or primary["static"]["stat_text"][coefficient] != "150% more Damage per additional Stage"
        or len(ranks) != 40
        or any(
            ranks[str(level)] != primary["per_level"][str(level)].get("damage_multiplier", 100)
            or ranks[str(level)] * 100 != checked["parts"][0]["levels_bps"][level - 1]
            for level in range(1, 41)
        )
    ):
        raise ValueError("Worldcutter exact unenhanced Strike evidence changed")


def export(pob_archive: Path, repoe_archive: Path) -> dict:
    with tarfile.open(pob_archive, "r:gz") as src:
        pob = {f: pinned(read_member(src, f"pob/src/Data/Skills/{f}"), sha, f).decode()
            for f, sha in POB.items()}
    with tarfile.open(repoe_archive, "r:gz") as src:
        skills, gems = [json.loads(pinned(read_member(src, f), sha, f)) for f, sha in REPOE.items()]
    verify_worldcutter(pob["act_str.lua"], skills, gems)
    output = {}
    for name, file, action, native_component, caption, coefficient_id, cap_id, statement, cap_line, coefficient, cap, free, cast_ms in ROWS:
        gem = f"Metadata/Items/Gems/SkillGem{name}"
        item = gems[gem]
        active = skills[action]
        raw = active["stat_sets"][0]
        effects = {s["id"]: s.get("value") for s in raw["static"]["stats"]}
        snippet = block(pob[file], "skills", action)
        active_types = set(active["active_skill"]["types"])
        if (item["base_item"]["release_state"] != "released" or item["grants_skills"] != [action]
            or active["cast_time"] != cast_ms or not {"Channel", "Spell", "Hit", "Area", "Fire"} <= active_types
            or effects[coefficient_id] != coefficient or effects[cap_id] != cap
            or raw["static"]["stat_text"][coefficient_id] != statement
            or raw["static"]["stat_text"][cap_id] != cap_line
            or f'{{ "{coefficient_id}", {coefficient} }}' not in snippet or f'{{ "{cap_id}", {cap} }}' not in snippet
            or ("channelRelease = true" not in snippet and name == "Flameblast")
            or ('mod("Damage", "MORE", nil, ModFlag.Spell, 0, { type = "Multiplier", var = "FlameblastStage" })'
                not in snippet and name == "Flameblast")):
            raise ValueError(f"{name} source release scope or coefficient changed")
        pob_ranks = {rank: (int(low), int(high)) for rank, low, high in re.findall(
            r"\[(\d+)\] = \{ (\d+), (\d+), (?:\d+, )?statInterpolation = \{ 1, 1(?:, 1)?", snippet.split("statSets", 1)[1]
        )}
        pob_crits = {rank: float(crit) for rank, crit in re.findall(r"\[(\d+)\] = \{ critChance = ([\d.]+),", snippet.split("statSets", 1)[0])}
        crit = raw["static"]["crit_chance"]
        cap_semantics = "including_first" if free == 0 else "after_first"
        ranges = {}
        for rank in map(str, range(1, 41)):
            pair = tuple(x["value"] for x in raw["per_level"][rank]["stats"][:2])
            if pair != pob_ranks.get(rank) or pob_crits.get(rank) != crit / 100:
                raise ValueError(f"{name} source damage or crit disagreement at rank {rank}")
            ranges[rank] = pair
        output[gem] = {
            "action": action, "native_component": native_component, "name": name, "part": caption,
            "basis": cap_semantics, "more_per_stage_pct": coefficient, "maximum_stages": cap,
            "listed_unit_ms": cast_ms, "crit_hundredths": crit, "ranks": ranges,
            "coefficient_line": statement, "cap_line": cap_line,
        }
    return {"schema": 1, "rows": output, "pob_sha256": POB,
        "reviewed_engine_sha256": ENGINE, "repoe_sha256": REPOE}


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--pob-archive", type=Path, required=True)
    p.add_argument("--repoe-archive", type=Path, required=True)
    p.add_argument("--pob-engine-dir", type=Path)
    p.add_argument("--check", action="store_true")
    args = p.parse_args()
    if args.pob_engine_dir:
        verify_engine(args.pob_engine_dir)
        print("Raw pinned PoB files verified: full stages and stages after first; one scaled multiplier.")
    else:
        print("Stage-origin interpretation: reviewed PoB engine provenance (raw engine modules not in archives).")
    encoded = json.dumps(export(args.pob_archive, args.repoe_archive),
        sort_keys=True, separators=(",", ":")) + "\n"
    if args.check:
        if OUT.read_text() != encoded:
            raise SystemExit("Pinned stage release evidence differs")
    else:
        OUT.write_text(encoded)
    print("Flameblast and Volcano: 40 independently matching Fire base ranks each, distinct stage origins. Worldcutter: 40 independently matching unenhanced Strike coefficients; additional-stage scalar verified.")


if __name__ == "__main__":
    main()
