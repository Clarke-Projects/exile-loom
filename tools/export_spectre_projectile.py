#!/usr/bin/env python3
"""Replay exact ordinary bound Zealot projectile hit evidence offline."""
import argparse
import gzip
import hashlib
import json
import math
import re
import sqlite3
import tarfile
from pathlib import Path

from export_secondary_triggers import PIN_GEMS, PIN_SKILLS
from export_spectre_basic_hits import nums
from export_spectres import NUMBER, SKILLS_PATH, SKILLS_SHA, arr, blocks, verified
from export_weapon_attack_curves import direct_table
from source_archive import read_member

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "crates/calc/src/spectre-projectile-data.json"
FIXTURE = ROOT / "tools/fixtures/pob-v0.26.0-spectre-projectile.tar.gz"
SOURCE_CHECKSUM = "7b5e56a44d3fcbf995fc6abe4ed1750a4f246e1bdd03c04fe853c7e81b92ba95"
PINS = {
    "Data/Misc.lua": "def98979b468675900a4a1c1fd0f9fb2198cae590a7430c47d4996ff15e608d4",
    "Data/Spectres.lua": "60dbf6517f8845868090d148e38ea3f858c8a1e368a7230c6cae4cb6b906c89d",
    "LICENSE.md": "b61f62cf2b8e301ef2a4a3c5f7de9460fea53327edf9f260b7c746502fc6bf97",
    "Modules/CalcActiveSkill.lua": "6fbbb67e87f84b497f70211530335f1e576d4b8865d30de01bd1f8d4d8abfee1",
    "Modules/CalcPerform.lua": "fd691bf2e5de73a1ee2bcc01031c438ae6bc946f4e1a028458c832555bbf5efd",
    "Modules/CalcTools.lua": "83bdbea3790a49ef05fe1050acf1d489cf8cac90865ba31f7bc4a7a5abefcd2c",
    "Modules/Data.lua": "7f49fba3ad9b3a3806dcfa1e1a18fb5b6febf5c84a68dad15566fa3d4989403c",
}
ACTORS = (
    ("01", "Lightning", [[4, 11], [108, 327], [158, 478]], [317, 957]),
    ("02", "Fire", [[6, 9], [187, 280], [272, 408]], [543, 815]),
)
BIND = "Metadata/Items/Gems/SkillGemBindSpectre"
SUMMON = "Metadata/Items/Gems/SkillGemSummonSpectre"


def rounded(value: float) -> int:
    return math.floor(value + 0.5)


def numeric(lua: str, key: str) -> float:
    hit, = re.findall(r"^\s+" + key + r" = (" + NUMBER + r"),", lua, flags=re.MULTILINE)
    return float(hit)


def export(catalog: Path, pob: Path, repoe: Path) -> dict:
    if hashlib.sha256(FIXTURE.read_bytes()).hexdigest() != SOURCE_CHECKSUM:
        raise ValueError("Unexpected Spectre proof supplement hash")
    with tarfile.open(FIXTURE, "r:gz") as src:
        if sorted(src.getnames()) != sorted(PINS):
            raise ValueError("Unexpected Spectre proof supplement content")
        text = {member: verified(read_member(src, member), pin) for member, pin in PINS.items()}
    active = text["Modules/CalcActiveSkill.lua"]
    if (r'activeGrantedEffect.name:match("^Spectre")' not in active
            or "minionList = copyTable(env.build.spectreList)" not in active
            or "data.minionLevelTable[activeSkill.activeEffect.level]" not in active
            or "activeEffect.actorLevel = activeSkill.actor.minionData and activeSkill.actor.level" not in active
            or 'minion.hiddenDamageFixup * 100, "Hidden Level Scaling"' not in text["Modules/CalcPerform.lua"]
            or 'SpectreBeastDamageFixup = 1.25' not in text["Modules/Data.lua"]
            or 'statSetLevel.statInterpolation[index] == 3' not in text["Modules/CalcTools.lua"]):
        raise ValueError("Unexpected Spectre actor and scale formula")
    with tarfile.open(repoe, "r:gz") as src:
        skills = json.loads(verified(read_member(src, "rep-skills.min.json"), PIN_SKILLS))
        gems = json.loads(verified(read_member(src, "rep-skill_gems.min.json"), PIN_GEMS))
    db_file = catalog / "skill-gems.sqlite"
    checksum = hashlib.sha256(db_file.read_bytes()).hexdigest()
    if checksum != json.loads((catalog / "manifest.json").read_text())["files"][db_file.name]:
        raise ValueError("Unexpected native skill database")
    with sqlite3.connect(db_file.resolve().as_uri() + "?mode=ro&immutable=1", uri=True) as db:
        for gem, owner in [(BIND, "BindSpectrePlayer"), (SUMMON, "SummonSpectrePlayer")]:
            raw, = db.execute("SELECT detail_json FROM entries WHERE id=?", (gem,)).fetchone()
            detail = json.loads(raw)
            effect, = detail["effects"]
            if detail["state"] != "released" or effect["id"] != owner or gems[gem]["grants_skills"] != [owner]:
                raise ValueError(f"{gem}: unmatched native actor grant")
    if ("transforming this gem to instead allow you to summon" not in skills["BindSpectrePlayer"]["active_skill"]["description"]
            or "Summon the spirit of the bound monster" not in skills["SummonSpectrePlayer"]["active_skill"]["description"]):
        raise ValueError("Unverified exact capture-to-summon transform")
    summon_stats = [entry for statset in skills["SummonSpectrePlayer"]["stat_sets"]
                    for entry in statset["static"]["stats"]
                    if entry["id"] == "active_skill_hidden_minion_damage_+%_final"]
    if len(summon_stats) != 1 or summon_stats[0]["value"] != 25:
        raise ValueError("RePoE no longer agrees with the hidden Spectre scaling modifier")
    native_path = ROOT / "sources/spectres-v0.26.0.json.gz"
    if hashlib.sha256(native_path.read_bytes()).hexdigest() != "0b5ef827a8b732a15452f79f2956aec11a35fc33d207cdb8068a8962063b6eac":
        raise ValueError("Unexpected normalized native Spectre source pin")
    with gzip.open(native_path, "rt") as source:
        native = json.load(source)
    raw_monsters = dict(blocks(text["Data/Spectres.lua"], "minions"))
    with tarfile.open(pob, "r:gz") as src:
        spectre_lua = verified(read_member(src, SKILLS_PATH), SKILLS_SHA)
    actions = dict(blocks(spectre_lua, "skills"))
    d, a, r = [nums(text["Data/Misc.lua"], n) for n in ("monsterDamageTable", "monsterAllyDamageTable", "minionLevelTable")]
    constant = re.search(r'\["SkillDamageBaseEffectiveness"\] = ([\d.]+)', text["Data/Misc.lua"])
    if constant is None or float(constant[1]) != 3.885209:
        raise ValueError("Unexpected raw game effectiveness constant")
    rows = {}
    for suffix, element, golden, minion_modded in ACTORS:
        mid = "Metadata/Monsters/BoneCultists/BoneCultist_Zealots/BoneCultistZealot" + suffix
        action = "MPSBoneCultistZealot" + element
        owner, = [v for v in native["rows"] if action in v["actions"]]
        monster, = [key for key, raw in raw_monsters.items() if action in arr(raw, "skillList")]
        if owner["id"] != mid or monster != mid:
            raise ValueError("Unexpected owner/actor combination")
        raw = raw_monsters[mid]
        if "hostile =" in raw or 'mod("StunDuration", "OVERRIDE", 2.933, 0, 0)' not in raw:
            raise ValueError("Actor modifier scope changed")
        modblock = direct_table(raw, 1, "modList")
        if modblock is None or modblock.count("mod(") != 1:
            raise ValueError("Unreviewed intrinsic actor modifier")
        jf = native["action_details"][action]
        sh = skills[action]
        lua = actions[action]
        types = {"Spell", "Projectile", "ProjectilesFromUser", "Triggerable", "Hit", "AttackInPlace"}
        if (set(jf["classified_types"]) != types or set(sh["active_skill"]["types"]) != types
                or jf["uses_animation_length"] or jf["cooldown_ms"] is not None or jf["stored_uses"] is not None
                or jf["cast_time_ms"] != 1333 or sh["cast_time"] != 1333 or "castTime = 1.333" not in lua
                or '"Projectile"' not in lua or "number_of_projectiles" in lua.lower()):
            raise ValueError("Unexpected primary spell action/timing/scope")
        setdata, = sh["stat_sets"]
        stats = setdata["static"]["stats"]
        expected_stats = [f"spell_{end}_base_{element.lower()}_damage" for end in ("minimum", "maximum")]
        if setdata["id"] != action or [v["id"] for v in stats[:2]] != expected_stats:
            raise ValueError("Element/range no longer matches pinned action")
        effect_rank = re.search(r"\[1\] = \{ ([\d.]+), ([\d.]+), statInterpolation = \{ 3, 3, \}, actorLevel = 1, \}", lua)
        if effect_rank is None:
            raise ValueError("Unexpected spell interpolation")
        base, inc, exp = [numeric(lua, n) for n in (
            "baseEffectiveness", "incrementalEffectiveness", "damageIncrementalEffectiveness"
        )]
        crit = float(re.findall(r"\[1\] = \{ critChance = ([\d.]+), levelRequirement = 0, \},", lua)[0])
        coefficients = [float(effect_rank[1]), float(effect_rank[2])]
        if [rounded(3.885209 * base * v) for v in coefficients] != [p["value"] for p in stats[:2]]:
            raise ValueError("PoB vs RePoE actor-level-one source range mismatch")
        ranks: list[list[float]] = []
        for lv in map(int, r):
            scale = 3.885209 * base * (1 + inc * (lv - 1)) * (1 + exp) ** (lv - 1)
            lo, hi = [rounded(scale * c) for c in coefficients]
            hidden = rounded(a[lv - 1] / d[lv - 1] * 1.25 * 100) / 100
            ranks.append([lo, hi, hidden, lv])
        for rank, pair in zip((1, 17, 20), golden, strict=True):
            lo, hi, mult, _ = ranks[rank - 1]
            if [rounded(lo * mult), rounded(hi * mult)] != pair:
                raise ValueError("Differential forecast disagrees with isolated headless goldens")
        lo, hi, mult, _ = ranks[19]
        if [rounded(lo * mult * 2), rounded(hi * mult * 2)] != minion_modded:
            raise ValueError("Typed minion +100% differential no longer matches")
        rows[mid] = {"action": action, "name": owner["name"], "element": element.lower(),
                     "crit": crit, "listed_cast_ms": 1333, "ranks": ranks,
                     "pob_file": SKILLS_PATH, "pob_sha256": SKILLS_SHA}
    return {"schema": 1, "bind": BIND, "summon": SUMMON, "rows": rows, "native_skill_db_sha256": checksum,
            "source_fixture_sha256": SOURCE_CHECKSUM, "source_files_sha256": PINS}


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--catalog", type=Path, required=True)
    p.add_argument("--pob-archive", type=Path, required=True)
    p.add_argument("--repoe-archive", type=Path, required=True)
    p.add_argument("--check", action="store_true")
    args = p.parse_args()
    rendered = json.dumps(export(args.catalog, args.pob_archive, args.repoe_archive),
                          sort_keys=True, separators=(",", ":")) + "\n"
    if args.check:
        if OUT.read_text() != rendered:
            raise SystemExit("Pinned Spectre projectile rows differ")
    else:
        OUT.write_text(rendered)
    print("Verified 2 exactly owned Spectre projectile actions, 40 ranks each, no AI cadence")


if __name__ == "__main__":
    main()
