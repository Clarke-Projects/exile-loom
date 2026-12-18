#!/usr/bin/env python3
"""Check the runtime timed-DoT contracts against exact archived source and native catalog."""

import argparse
import hashlib
import json
import re
import sqlite3
import tarfile
from contextlib import closing
from pathlib import Path

from export_secondary_triggers import PIN_GEMS, PIN_SKILLS
from export_support_reservation import PINNED_FILES, SUPPORT
from export_weapon_attack_curves import direct_table, po_actions
from source_archive import read_member

ROOT = Path(__file__).resolve().parents[1]
PINS = ROOT / "crates/calc/src/timed_dot.rs"
DURATION = "base_skill_effect_duration"
MORE = "support_more_duration_skill_effect_duration_+%_final"
CAST = "base_cast_speed_+%"
COST = "support_inspiration_cost_+%_final"
CHAOS_RANK = "supported_chaos_skill_gem_level_+"
RUNTIME_RULE = re.compile(
    r'Rule\s*\{\s*gem: "([^"]+)",\s*action: "([^"]+)",\s*component: "([^"]+)",'
    r'\s*duration_line: "([^"]+)",\s*duration_ms: (\d+)\.,'
    r'\s*application: Application::(\w+),\s*\}'
)
RUNTIME_SUPPORT = re.compile(
    r'"(Metadata/Items/Gems/SupportGem[^"]+)"\s*=>\s*Some\(\(\s*(\d+)\.,'
    r'\s*"([^"]+)",\s*"([^"]+)",\s*\)\)'
)
SUPPORTS = {
    "SupportGemPersistence": ("ProlongedDurationSupportPlayer", MORE, 30, "Supported Skills have 30% more Skill Effect Duration"),
    "SupportGemPersistenceTwo": ("ProlongedDurationSupportPlayerTwo", MORE, 35, "Supported Skills have 35% more Skill Effect Duration"),
    "SupportGemArcaneTempo": ("SupportRapidCastingPlayer", CAST, 15, "Supported Skills have 15% increased Cast Speed"),
    "SupportGemArcaneTempoTwo": ("SupportRapidCastingPlayerTwo", CAST, 20, "Supported Skills have 20% increased Cast Speed"),
    "SupportGemInspiration": ("SupportEfficiencyPlayer", COST, -30, "Supported Skills have 30% less Cost"),
    "SupportGemInspirationTwo": ("SupportEfficiencyPlayerTwo", COST, -40, "Supported Skills have 40% less Cost"),
    "SupportGemChaosMastery": ("SupportChaosMasteryPlayer", CHAOS_RANK, 1, "+1 to Level of Supported Chaos Skills"),
}
APPLICATION = {
    "ProjectileHit": ("Projectile", ("damage over time", "hit"), "Debuff"),
    "ChosenEnemy": ("Spell", ("afflict a single enemy", "damage over time"), "Debuff"),
    "EnemyWithinRitual": ("TargetsDestructibleCorpses", ("mark a", "nearby enemies"), "Ritual"),
}


def require(ok: bool, context: str) -> None:
    if not ok:
        raise ValueError(f"Timed DoT source mismatch: {context}")


def catalog_row(db: sqlite3.Connection, gem: str) -> dict:
    row = db.execute("SELECT detail_json FROM entries WHERE id=?", (gem,)).fetchone()
    if not row:
        raise ValueError(f"No native catalog row: {gem}")
    return json.loads(row[0])


def connect(catalog: Path, file: str) -> sqlite3.Connection:
    path = catalog / file
    manifest = json.loads((catalog / "manifest.json").read_text())
    require(hashlib.sha256(path.read_bytes()).hexdigest() == manifest["files"][file], file)
    return sqlite3.connect(path.resolve().as_uri() + "?mode=ro&immutable=1", uri=True)


def check_spell(contract: tuple[str, str, str, str, str, str], skills: dict, gems: dict,
                native: dict, lua: str) -> None:
    gem, action, label, duration_line, ms, application = contract
    raw = skills[action]
    active = raw["active_skill"]
    need_type, words, duration_name = APPLICATION[application]
    desc = active["description"].replace("[", "").replace("]", "").lower()
    po_desc = re.search(r'^\tdescription = "([^"]+)"', lua, re.MULTILINE)
    require(po_desc is not None, f"{action}: PoB application description absent")
    assert po_desc is not None
    require(all(word in desc and word in po_desc[1].lower() for word in words),
            f"{action}: changed application")
    effect, = native["effects"]
    require(native["state"] == "released" and gems[gem]["grants_skills"] == [action]
            and effect["id"] == action and active["is_manually_casted"]
            and not active["is_skill_totem"] and need_type in effect["types"]
            and set(effect["types"]) == set(active["types"]), f"{action}: owner/type")
    stat_set, = [v for v in raw["stat_sets"] if (v.get("label") or [v["id"]])[0] == label]
    time, = [s for s in stat_set["static"]["stats"] if s["id"] == DURATION]
    pob_sets = re.split(r"^\t\t\[\d+\] = \{", direct_table(lua, 1, "statSets"),
                        flags=re.MULTILINE)[1:]
    pob_label = "Damage over Time" if label == "DamageOverTime" else po_skill_name(lua)
    pob_set, = [body for body in pob_sets if f'label = "{pob_label}"' in body]
    pob_time, = re.findall(r'\{ "base_skill_effect_duration", (\d+) \}', pob_set)
    require(time["type"] == "constant" and time["value"] == int(ms) == int(pob_time),
            f"{action}: base duration")
    require(duration_line == f"{duration_name} duration is {int(ms) / 1000:g} seconds"
            and duration_line in effect["always"], f"{action}: native duration identity")
    for rank in map(str, range(1, 41)):
        same, = [part for part in effect["levels"][rank]["effects"] if part["set"] == label]
        rates = [line for line in same["lines"]
                 if re.fullmatch(r"Deals \d+(?:\.\d+)? Chaos [Dd]amage per second", line)]
        require(len(rates) == 1, f"{action}: native unconditional DoT component at rank {rank}")


def po_skill_name(lua: str) -> str:
    name = re.search(r'^\tname = "([^"]+)"', lua, re.MULTILINE)
    if name is None:
        raise ValueError("Missing PoB skill name")
    return name[1]


def verify(catalog: Path, pob: Path, repoe: Path, runtime: str) -> None:
    with tarfile.open(repoe, "r:gz") as archive:
        skill_bytes = read_member(archive, "rep-skills.min.json")
        gem_bytes = read_member(archive, "rep-skill_gems.min.json")
    require(hashlib.sha256(skill_bytes).hexdigest() == PIN_SKILLS
            and hashlib.sha256(gem_bytes).hexdigest() == PIN_GEMS, "RePoE archive")
    skills, gems = json.loads(skill_bytes), json.loads(gem_bytes)
    po, hashes = po_actions(pob)
    require(hashes["pob/src/Data/Skills/act_int.lua"] ==
            "3b56617bca91bb4b656bd8db25e9ed1bdd53cc8828cf2c8cfe214b06b0f5c666", "PoB active source")
    runtime_rules = runtime.split("const RULES: &[Rule] = &[", 1)[1].split("];", 1)[0]
    contracts = RUNTIME_RULE.findall(runtime_rules)
    require(len(contracts) == 4 and len({row[0] for row in contracts}) == 4
            and not RUNTIME_RULE.sub("", runtime_rules).replace(",", "").strip(), "runtime rule inventory")
    strongest = runtime.split("const STRONGEST_ONLY_ACTIONS: &[&str] = &[", 1)[1].split("];", 1)[0]
    strongest_actions = re.findall(r'"(\w+)"', strongest)
    require(strongest_actions == ["EssenceDrainPlayer", "ContagionPlayer"],
            "strongest-only scenario action inventory")
    with closing(connect(catalog, "skill-gems.sqlite")) as db:
        for contract in contracts:
            gem, action, *_ = contract
            file, lua = po[action]
            require(file == "pob/src/Data/Skills/act_int.lua", f"{action}: PoB file")
            check_spell(contract, skills, gems, catalog_row(db, gem), lua)
            if action in strongest_actions:
                effect = po_skill_name(lua)
                require('skill("debuff", true)' in lua
                        and 'type = "GlobalEffect", effectType = "Debuff", '
                            f'effectName = "{effect}"' in lua
                        and not re.search(r"DotCanStack|dotIsBurningGround|dotIsCausticGround", lua),
                        f"{action}: PoB named non-stacking debuff scope")

    po_supports: dict[str, str] = {}
    with tarfile.open(pob, "r:gz") as archive:
        for file in PINNED_FILES:
            raw = read_member(archive, f"pob/src/Data/Skills/{file}")
            require(hashlib.sha256(raw).hexdigest() == PINNED_FILES[file], file)
            text = raw.decode()
            matches = list(SUPPORT.finditer(text))
            for i, current in enumerate(matches):
                end = matches[i + 1].start() if i + 1 < len(matches) else len(text)
                po_supports[current[1]] = text[current.end():end]
    runtime_links = runtime.split("let more = match link.id {", 1)[1].split("_ => return None", 1)[0]
    runtime_more = {g.rsplit("/", 1)[1]: (a, int(n), line)
                    for g, n, a, line in RUNTIME_SUPPORT.findall(runtime_links)}
    require(set(re.findall(r'Metadata/Items/Gems/(SupportGem\w+)', runtime_links)) == set(SUPPORTS),
            "runtime safe-link inventory")
    require(runtime_more == {g: (a, n, line) for g, (a, stat, n, line) in SUPPORTS.items() if stat == MORE},
            "runtime duration support identity and value")
    with closing(connect(catalog, "support-gems.sqlite")) as db:
        for name, (action, stat, amount, line) in SUPPORTS.items():
            gem = f"Metadata/Items/Gems/{name}"
            native = catalog_row(db, gem)
            effect, = [e for e in native["effects"] if "supportRules" in e]
            raw = skills[action]
            repo_stat, = raw["stat_sets"][0]["static"]["stats"]
            require(native["state"] == "released" and gems[gem]["grants_skills"] == [action]
                    and effect["id"] == action and effect["supportRules"] == raw["support_gem"]
                    and raw["is_support"] and line in effect["always"], f"{gem}: support identity")
            require((repo_stat["id"], repo_stat["type"], repo_stat["value"]) ==
                    (stat, "constant", amount) and f'{{ "{stat}", {amount} }}' in po_supports[action],
                    f"{action}: exact support stat and amount")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--catalog", type=Path, required=True)
    parser.add_argument("--pob-archive", type=Path, required=True)
    parser.add_argument("--repoe-archive", type=Path, required=True)
    args = parser.parse_args()
    verify(args.catalog, args.pob_archive, args.repoe_archive, PINS.read_text())
    print("Timed DoT: 4 application stat sets and 7 exact support identities verified.")


if __name__ == "__main__":
    main()
