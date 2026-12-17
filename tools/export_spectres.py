#!/usr/bin/env python3
"""Normalise the project's exact PoB2 inputs without loading or executing Lua."""
import argparse
import gzip
import hashlib
import json
import re
import tarfile
from collections import defaultdict
from pathlib import Path

from source_archive import read_member

SOURCE_SHA = "60dbf6517f8845868090d148e38ea3f858c8a1e368a7230c6cae4cb6b906c89d"
SKILLS_SHA = "1fe29d11a5339c4a1ee13289794fe04fcf0ac078697efd7672b356f48498dbb3"
SKILLS_PATH = "pob/src/Data/Skills/spectre.lua"
REPOE_SHA = "39ca1cded54ea2d097faceb079451169d8ddfdbcd13c4f19d9a7c81806ad267b"
REPOE_PATH = "rep-skills.min.json"
REPOE_URL = "https://repoe-fork.github.io/poe2/skills.min.json"
ORIGIN = "https://github.com/PathOfBuildingCommunity/PathOfBuilding-PoE2/blob/v0.26.0/src/Data/"
RUNTIME = Path(__file__).resolve().parents[1] / "sources/spectres-v0.26.0.json.gz"
QUOTED = r'"(?:[^"\\]|\\.)*"'
NUMBER = r"-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?"

def digest(data):
    return hashlib.sha256(data).hexdigest()

def verified(data, expected):
    if digest(data) != expected:
        raise ValueError(f"source hash mismatch: expected {expected}")
    return data.decode("utf-8")

def blocks(text, table):
    pattern = rf'^{table}\[({QUOTED})\] = \{{\n(.*?)^\}}'
    found = re.findall(pattern, text, re.MULTILINE | re.DOTALL)
    if len(found) != len(re.findall(rf"^{table}\[", text, re.MULTILINE)):
        raise ValueError(f"could not account for every definition in {table}")
    return [(json.loads(key), body) for key, body in found]

def scalar(body, field, pattern, required=True):
    match = re.search(rf"^\t{field} = ({pattern}),$", body, re.MULTILINE)
    if match:
        return json.loads(match[1])
    if required or re.search(rf"^\t{field}\s*=", body, re.MULTILINE):
        raise ValueError(f"unrecognised or missing {field}")
    return None

def arr(body, field):
    match = re.search(rf"^\t{field} = \{{([^{{}}]*)\}},$", body, re.MULTILINE | re.DOTALL)
    if not match:
        raise ValueError(f"missing list {field}")
    # Disallow an unparsed fragment instead of silently dropping a source value.
    if re.sub(QUOTED, "", match[1]).replace(",", "").strip():
        raise ValueError(f"unsupported array syntax: {field}")
    return [json.loads(v) for v in re.findall(QUOTED, match[1])]

DAMAGE_TYPES = ("physical", "fire", "cold", "lightning", "chaos")
DAMAGE_EVIDENCE = re.compile(
    r"(?:(?:spell|attack|secondary)_maximum_base_(physical|fire|cold|lightning|chaos)_damage"
    r"|active_skill_base_(?:physical|fire|cold|lightning|chaos|all)_damage_%_to_"
    r"(?:convert_to|gain_as)_(physical|fire|cold|lightning|chaos))"
)

def damage_evidence(stat_sets):
    # Positive numeric damage stats only. Never infer from names, skill tags,
    # visuals, ailments, resistances, or the absence of a conversion stat.
    evidence = defaultdict(set)
    for statset in stat_sets:
        stats = statset.get("static", {}).get("stats", ())
        if any(s["id"] == "base_deal_no_damage" and s.get("value", 0) > 0 for s in stats):
            continue
        converted = defaultdict(float)
        for stat in stats:
            m = re.fullmatch(r"active_skill_base_([a-z]+)_damage_%_to_convert_to_[a-z]+", stat["id"])
            if m and stat.get("value", 0) > 0:
                converted[m[1]] += stat["value"]
        for stat in stats:
            match = DAMAGE_EVIDENCE.fullmatch(stat["id"])
            if not match or not stat.get("value", 0) > 0:
                continue
            element = match[1] or match[2]
            # Do not advertise a base type that this set fully converts away.
            if match[1] and converted[element] >= 100:
                continue
            evidence[element].add(stat["id"])
    return {element: sorted(evidence[element]) for element in DAMAGE_TYPES if evidence[element]}

def project(source, skill_source, repoe):
    raw = defaultdict(list)
    for key, body in blocks(source, "minions"):
        fields = {
            "id": key,
            "name": scalar(body, "name", QUOTED),
            "family": scalar(body, "monsterCategory", QUOTED),
            "locations": arr(body, "spawnLocation"),
            "tags": arr(body, "monsterTags"),
            "actions": arr(body, "skillList"),
            "spirit": scalar(body, "spectreReservation", NUMBER),
            "life_multiplier": scalar(body, "life", NUMBER),
            "damage_multiplier": scalar(body, "damage", NUMBER),
            "damage_spread": scalar(body, "damageSpread", NUMBER),
            "attack_time_s": scalar(body, "attackTime", NUMBER),
            "crit_chance_percent": scalar(body, "critChance", NUMBER),
            "resists": [scalar(body, f"{element}Resist", NUMBER) for element in (
                "fire", "cold", "lightning", "chaos")],
        }
        for native_field, json_field in [
            ("armour", "armour_multiplier"), ("evasion", "evasion_multiplier"),
            ("energyShield", "energy_shield_life_fraction"),
            ("accuracy", "accuracy_multiplier"), ("baseMovementSpeed", "movement_speed_raw"),
            ("attackRange", "attack_range_raw"), ("weaponType1", "weapon_type_1"),
            ("weaponType2", "weapon_type_2"),
        ]:
            value = scalar(body, native_field, QUOTED if native_field.startswith("weapon") else NUMBER, False)
            if value is not None:
                fields[json_field] = value
        raw[key].append((body, fields))

    duplicates = []
    rows = []
    for key, defs in sorted(raw.items()):
        if len(defs) != 1:
            kept = defs[-1][1]
            differences = sorted({
                field for _, superseded in defs[:-1]
                for field in kept.keys() | superseded.keys()
                if kept.get(field) != superseded.get(field)
            })
            if differences:
                raise ValueError(f"duplicate changes published facts for {key}: {differences}")
            duplicates.append({
                "id": key, "definitions": len(defs),
                "raw_identical": all(body == defs[-1][0] for body, _ in defs),
            })
        rows.append(defs[-1][1])  # Same final-definition precedence as the upstream table.

    raw_actions = defaultdict(list)
    references = {a for row in rows for a in row["actions"]}
    for key, body in blocks(skill_source, "skills"):
        if key not in references:
            continue
        flags = re.search(r"^\tskillTypes = \{([^{}]*)\},$", body, re.MULTILINE)
        if not flags:
            raise ValueError(f"missing skill flags: {key}")
        raw_actions[key].append({
            "name": scalar(body, "name", QUOTED),
            "classified_types": re.findall(r"\[SkillType\.(\w+)\] = true", flags[1]),
            "source_cast_time_s": scalar(body, "castTime", NUMBER),
        })
    # Explicitly mark an ambiguous source join instead of assuming equivalence.
    action_conflicts = sorted(k for k, v in raw_actions.items() if any(x != v[-1] for x in v))
    pob_action_details = {k: v[-1] for k, v in sorted(raw_actions.items()) if k not in action_conflicts}
    action_details = {}
    for key in sorted(references):
        native = repoe.get(key)
        if native is None:
            continue
        skill = native["active_skill"]
        if native["is_support"] or not isinstance(skill, dict):
            raise ValueError(f"{key} does not denote an active skill in pinned RePoE")
        cast_ms = native["cast_time"]
        static = native.get("static", {})
        pob = pob_action_details.get(key)
        if pob and (
            abs(pob["source_cast_time_s"] - cast_ms / 1000) > 1e-10
            or set(pob["classified_types"]) & {"Attack", "Spell"}
                != set(skill.get("types", [])) & {"Attack", "Spell"}
        ):
            raise ValueError(f"{key}: PoB timing or Attack/Spell classification disagrees with RePoE")
        stat_sets = native["stat_sets"]
        action_details[key] = {
            "pob_name": pob["name"] or None if pob else None,
            "game_name": skill.get("display_name") or None,
            "classified_types": skill.get("types", []),
            "cast_time_ms": cast_ms,
            "damage_evidence": damage_evidence(stat_sets),
            "cooldown_ms": static.get("cooldown"),
            "stored_uses": static.get("stored_uses"),
            "uses_animation_length": any(
                stat["id"] == "action_attack_or_cast_time_uses_animation_length"
                for statset in stat_sets for stat in statset.get("static", {}).get("stats", ())
            ),
        }
    return {
        "schema": 2,
        "catalog_release": "poe2-1.0.0.4-native-seed-v1",
        "source_release": "Path of Building Community PoE2 v0.26.0",
        "source_url": ORIGIN + "Spectres.lua",
        "source_sha256": SOURCE_SHA,
        "actions_url": ORIGIN + "Skills/spectre.lua",
        "actions_sha256": SKILLS_SHA,
        "repoe_url": REPOE_URL,
        "repoe_sha256": REPOE_SHA,
        "coverage": {
            "source_definitions": sum(map(len, raw.values())),
            "unique_native_ids": len(rows),
            "unresolved_native_ids": 0,
            "duplicate_definitions": duplicates,
            "distinct_action_ids": len(references),
            "resolved_action_ids": len(action_details),
            "action_ids_with_damage_evidence": sum(bool(r["damage_evidence"]) for r in action_details.values()),
            "pob_named_action_ids": sum(bool(r["pob_name"]) for r in action_details.values()),
            "named_action_ids": sum(bool(r["pob_name"] or r["game_name"]) for r in action_details.values()),
            "action_ids_with_cooldown": sum(r["cooldown_ms"] is not None for r in action_details.values()),
            "unresolved_action_ids": len(references) - len(action_details),
            "conflicting_action_ids": action_conflicts,
        },
        "rows": rows,
        "action_details": action_details,
    }

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("spectres_lua", type=Path)
    parser.add_argument("skills_archive", type=Path)
    parser.add_argument("repoe_archive", type=Path)
    parser.add_argument("--out", type=Path, default=RUNTIME)
    parser.add_argument("--verify", action="store_true")
    args = parser.parse_args()
    source = verified(args.spectres_lua.read_bytes(), SOURCE_SHA)
    with tarfile.open(args.skills_archive, "r:gz") as t:
        skill_source = verified(read_member(t, SKILLS_PATH), SKILLS_SHA)
    with tarfile.open(args.repoe_archive, "r:gz") as t:
        repoe = json.loads(verified(read_member(t, REPOE_PATH), REPOE_SHA))
    doc = project(source, skill_source, repoe)
    data = (json.dumps(doc, ensure_ascii=False, sort_keys=True, separators=(",", ":")) + "\n").encode()
    if args.verify:
        if gzip.decompress(args.out.read_bytes()) != data:
            raise SystemExit("packed Spectre projection does not match pinned inputs")
    else:
        args.out.write_bytes(gzip.compress(data, compresslevel=9, mtime=0))
    print(json.dumps(doc["coverage"], indent=2))
    print("Normalised JSON SHA-256:", digest(data))

if __name__ == "__main__":
    main()
