#!/usr/bin/env python3
"""Project only a reviewed ordinary Spectre basic action from hashed Lua game data."""

import argparse
import gzip
import json
import math
import re
import tarfile
from pathlib import Path

from export_spectres import (
    NUMBER,
    SKILLS_PATH,
    SKILLS_SHA,
    SOURCE_SHA,
    arr,
    blocks,
    scalar,
    verified,
)

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "crates/calc/src/spectre-basic-data.json"
ACTION = "MASExtraAttackDistance6"
PINS = {
    "Spectres.lua": SOURCE_SHA,
    "Misc.lua": "def98979b468675900a4a1c1fd0f9fb2198cae590a7430c47d4996ff15e608d4",
    "CalcActiveSkill.lua": "6fbbb67e87f84b497f70211530335f1e576d4b8865d30de01bd1f8d4d8abfee1",
    "Data.lua": "7f49fba3ad9b3a3806dcfa1e1a18fb5b6febf5c84a68dad15566fa3d4989403c",
    "spectre.lua": SKILLS_SHA,
}


def nums(src, name):
    return [
        float(v)
        for v in re.search(r"data\." + name + r" = \{([^}]+)\}", src)[1].split(",")
        if v.strip()
    ]


def project(text):
    (skill,) = [b for i, b in blocks(text["spectre.lua"], "skills") if i == ACTION]
    assert scalar(skill, "name", r'"[^"]+"') == "Basic Attack"
    # Distance and animation metadata are allowed, and do not supply a hit multiplier.
    assert (
        "attack_maximum_action_distance_+" in skill
        and "[SkillType.Attack] = true" in skill
    )
    assert "damage" not in skill.lower() and "addedEffectiveness" not in skill
    assert "action_attack_or_cast_time_uses_animation_length" in skill
    assert (
        "PhysicalMin = floor(damage * (1 - minion.minionData.damageSpread))"
        in text["CalcActiveSkill.lua"]
    )
    assert (
        "floor(damageTable[minion.level]) * minion.minionData.damage"
        in text["CalcActiveSkill.lua"]
    )
    assert (
        "not minion.minionData.baseDamageIgnoresAttackSpeed"
        in text["CalcActiveSkill.lua"]
    )
    fixup_match = re.search(r"SpectreBeastDamageFixup = ([\d.]+)", text["Data.lua"])
    if fixup_match is None:
        raise ValueError("Pinned Spectre damage fixup is missing")
    fixup = float(fixup_match[1])
    assert fixup == 1.25
    d, a, r = [
        nums(text["Misc.lua"], n)
        for n in ("monsterDamageTable", "monsterAllyDamageTable", "minionLevelTable")
    ]
    with gzip.open(ROOT / "sources/spectres-v0.26.0.json.gz", "rt") as source:
        pinned = json.load(source)
    detail = pinned["action_details"][ACTION]
    assert detail["pob_name"] == "Basic Attack" and detail["damage_evidence"] == {}
    assert detail["cooldown_ms"] is None and detail["stored_uses"] is None
    references = {v["id"]: v for v in pinned["rows"]}
    assert len(references) == len(pinned["rows"])
    rows = {}
    for id, b in blocks(text["Spectres.lua"], "minions"):
        if ACTION not in arr(b, "skillList"):
            continue
        # Certain intrinsic modifiers are not hit modifiers. Fail if data changes.
        modlist = re.search(r"^\tmodList = \{(.*?)^\t\}", b, re.MULTILINE | re.DOTALL)
        for line in () if modlist is None else modlist[1].splitlines():
            line = line.strip()
            if line and not line.startswith("--"):
                assert re.match(
                    r'^mod\("(PhysicalDamageLifeLeech|StunDuration|BlockChance|BlockEffect)"',
                    line,
                ), line
        assert scalar(b, "baseDamageIgnoresAttackSpeed", r"true|false", False) is True
        assert "hostile =" not in b
        ref = references[id]
        for x, y in (
            ("damage", "damage_multiplier"),
            ("damageSpread", "damage_spread"),
            ("critChance", "crit_chance_percent"),
        ):
            assert scalar(b, x, NUMBER) == ref[y], id
        assert id not in rows and ACTION in ref["actions"]
        hits = []
        for level in r:
            level = int(level)
            s = math.floor(d[level - 1]) * scalar(b, "damage", NUMBER)
            low = math.floor(s * (1 - scalar(b, "damageSpread", NUMBER)) + 1e-10)
            high = math.floor(s * (1 + scalar(b, "damageSpread", NUMBER)) + 1e-10)
            mult = math.floor((a[level - 1] / d[level - 1] * fixup * 100) + 0.5) / 100
            hits.append([low, high, mult])
        rows[id] = {
            "action": ACTION,
            "name": ref["name"],
            "crit": scalar(b, "critChance", NUMBER),
            "hits": hits,
        }
    assert len(rows) == 9
    archive = json.loads((ROOT / "crates/calc/src/minion-damage-data.json").read_text())
    harvester = rows["Metadata/Monsters/PlagueBringer/PlagueBringer"]["hits"]
    assert all(
        v == harvester[int(k) - 1]
        for k, v in archive["rows"]["Plague Harvester"]["levels"].items()
    )
    return {
        "schema": 1,
        "source": "Path of Building Community PoE2 v0.26.0",
        "hashes": PINS,
        "rows": rows,
    }


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("sources", type=Path)
    p.add_argument("misc", type=Path)
    p.add_argument("skills", type=Path)
    p.add_argument("--verify", action="store_true")
    a = p.parse_args()
    with tarfile.open(a.skills) as t:
        member = t.extractfile(SKILLS_PATH)
        if member is None:
            raise ValueError(
                f"Pinned skill archive member is not a regular file: {SKILLS_PATH}"
            )
        with member:
            skill = member.read()
    raw = {
        n: verified(
            skill
            if n == "spectre.lua"
            else a.misc.read_bytes()
            if n == "Misc.lua"
            else (a.sources / n).read_bytes(),
            h,
        )
        for n, h in PINS.items()
    }
    text = (
        json.dumps(
            project(raw), ensure_ascii=False, separators=(",", ":"), sort_keys=True
        )
        + "\n"
    )
    if a.verify:
        assert OUT.read_text() == text
    else:
        OUT.write_text(text)


if __name__ == "__main__":
    main()
