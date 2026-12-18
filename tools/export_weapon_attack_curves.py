#!/usr/bin/env python3
"""Extract conservative weapon-base hit components from pinned PoB2 + RePoE.

Generated data does not claim attack activation, conversion, local rolls,
overlap, cadence, stance/charge effects or damage dealt to a target.
"""
import argparse
import hashlib
import json
import re
import sqlite3
import tarfile
from decimal import Decimal
from pathlib import Path

from source_archive import read_member

ROOT = Path(__file__).resolve().parents[1]
SKILLS = ("act_str.lua", "act_dex.lua", "act_int.lua", "other.lua")
SUPPORTED_TYPES = {
    "Bow": "Bows", "Claw": "Claws", "Crossbow": "Crossbows", "Dagger": "Daggers",
    "Flail": "Flails", "One Hand Axe": "One Hand Axes", "One Hand Mace": "One Hand Maces",
    "One Hand Sword": "One Hand Swords", "Spear": "Spears",
    # Pinned PoB2 Bases/staff.lua classifies melee Quarterstaves as Staff.
    # Spell Staves have no weapon-base Physical damage in the RePoE catalog.
    "Staff": "Quarterstaves",
    "Two Hand Axe": "Two Hand Axes", "Two Hand Mace": "Two Hand Maces",
    "Two Hand Sword": "Two Hand Swords",
}
UNMODELED_ACTION = {
    "DualWieldOnly", "OnlyGrantedFromOffhand", "UsedByProxy", "UsedByTotem", "SummonsTotem",
    "Minion", "Shapeshift", "Triggered", "InbuiltTrigger", "SkillGrantedBySupport", "Meta",
    "HasReservation", "SingleLevelSkill", "ShieldAttack", "RequiresShield",
}
NO_HIT = re.compile(
    r'"(?:base_deal_no_damage|display_statset_no_hit_damage|base_[a-z]+_damage_to_deal_per_minute)"'
)
CONVERSION = re.compile(r'"[^"]*(?:_to_convert_to_|_damage_convert_|_conversion_)[^"]*"')
KEYED_SKILL = re.compile(r'^skills\["([a-zA-Z0-9_]+)"\] = \{', re.MULTILINE)
LEVEL = re.compile(r"^\s*\[(\d+)\] = \{\s*(.*?)\s*\},\s*$", re.MULTILINE)
COEFFICIENT = re.compile(r"(?:^|,\s*)baseMultiplier = (\d+(?:\.\d+)?),")
WEAPON_TYPE = re.compile(r'^\s*\["([^"]+)"\] = (true|false),\s*$', re.MULTILINE)
PART = re.compile(r"^\t\t\[(\d+)\] = \{", re.MULTILINE)


def block_after(source, open_at):
    """Balanced generated Lua table: do not mistake quoted braces for syntax."""
    quote = None
    depth = 0
    i = open_at
    while i < len(source):
        c = source[i]
        if quote:
            if c == "\\":
                i += 2
                continue
            if c == quote:
                quote = None
        elif c in "\"'":
            quote = c
        elif source.startswith("--", i):
            end = source.find("\n", i)
            if end < 0:
                break
            i = end
        elif c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if depth == 0:
                return source[open_at + 1:i]
        i += 1
    raise ValueError("unbalanced generated Lua table")


def direct_table(source, indent, field):
    starts = list(re.finditer(r"^" + "\t" * indent + field + r" = \{", source, re.MULTILINE))
    return block_after(source, starts[0].end() - 1) if len(starts) == 1 else None


def coeffs(levels):
    if levels is None:
        return {}
    values = {}
    seen = set()
    for match in LEVEL.finditer(levels):
        level = int(match[1])
        if level in seen:
            return {}
        seen.add(level)
        found = list(COEFFICIENT.finditer(match[2]))
        if len(found) != 1:
            continue
        bps = Decimal(found[0][1]) * 10000
        # Exact under the stored scale: no rounding or interpolation.
        if bps == bps.to_integral_value() and 0 < bps <= 1_000_000 and 1 <= level <= 40:
            values[level] = int(bps)
    return values


def supported_levels(values):
    steps = []
    for level in range(1, 41):
        if level not in values:
            break
        steps.append(values[level])
    return steps if len(steps) >= 20 else None


def po_actions(archive):
    actions, hashes = {}, {}
    with tarfile.open(archive, "r:gz") as src:
        for name in SKILLS:
            file = "pob/src/Data/Skills/" + name
            data = read_member(src, file)
            hashes[file] = hashlib.sha256(data).hexdigest()
            lua = data.decode("utf-8")
            for m in KEYED_SKILL.finditer(lua):
                if m[1] in actions:
                    raise ValueError("ambiguous PoB effect ID: " + m[1])
                actions[m[1]] = (file, block_after(lua, m.end() - 1))
    return actions, hashes


DUAL_HIT_FLAG = "display_skill_hits_with_both_weapons_when_dual_wielding"
DUAL_DAMAGE_STAT = "active_skill_damage_+%_final_while_dual_wielding"


def verified_dual_damage(raw_sets, pos, label, part):
    """Match component labels and data across sources; no inferred hand rule."""
    if pos > len(raw_sets) or f'"{DUAL_HIT_FLAG}"' not in part:
        return None
    raw = raw_sets[pos - 1]
    if raw.get("label") and raw["label"][1] != label:
        return None
    def relevant(row):
        return {
            s["id"]: s.get("value", 1)
            for s in row.get("stats", [])
            if s is not None and s.get("id") in {DUAL_HIT_FLAG, DUAL_DAMAGE_STAT}
        }
    flags = relevant(raw.get("static", {}))
    if flags.get(DUAL_HIT_FLAG) != 1 or any(relevant(r) for r in raw["per_level"].values()):
        return None
    lua = re.findall(r'\{ "' + re.escape(DUAL_DAMAGE_STAT) + r'", (-?\d+) \}', part)
    if len(lua) > 1:
        return None
    penalty = flags.get(DUAL_DAMAGE_STAT, 0)
    if penalty != (int(lua[0]) if lua else 0) or not -100 <= penalty <= 100:
        return None
    return (100 + penalty) * 100


CONVERT_PREFIX = "active_skill_base_physical_damage_%_to_convert_to_"
CONVERT_TYPES = ("fire", "cold", "lightning", "chaos")
CONVERT_IDS = {CONVERT_PREFIX + name: name for name in CONVERT_TYPES}


def verified_conversion(raw_sets, pos, label, part, shared_conversion):
    """Only static component-local one-step conversion proven from both inputs."""
    if shared_conversion or pos > len(raw_sets):
        return None
    raw = raw_sets[pos - 1]
    if raw.get("label") and raw["label"][1] != label:
        return None
    keys = CONVERSION.findall(part)
    if not keys or any(key[1:-1] not in CONVERT_IDS for key in keys):
        return None
    relevant = [
        stat for stat in raw.get("static", {}).get("stats", [])
        if stat and CONVERSION.fullmatch('"' + stat.get("id", "") + '"')
    ]
    if any(stat["id"] not in CONVERT_IDS for stat in relevant):
        return None
    if any(
        stat and CONVERSION.fullmatch('"' + stat.get("id", "") + '"')
        for level in raw["per_level"].values()
        for stat in level.get("stats", [])
    ):
        return None
    lua = re.findall(r'\{ "(' + re.escape(CONVERT_PREFIX) + r'[a-z]+)", (\d+) \}', part)
    values = {stat["id"]: stat.get("value") for stat in relevant}
    if len(relevant) != len(values) or len(lua) != len(keys) or len(lua) != len(values):
        return None
    if values != {key: int(n) for key, n in lua}:
        return None
    if any(not isinstance(n, int) or not 1 <= n <= 100 for n in values.values()) or sum(values.values()) > 100:
        return None
    return {CONVERT_IDS[key]: n * 100 for key, n in values.items()}


def reviewed_parts(body, raw_sets):
    statsets = direct_table(body, 1, "statSets")
    if statsets is None:
        return [], []
    primary = coeffs(direct_table(body, 1, "levels"))
    parts, omitted = [], []
    shared_scope = body.split("\n\tstatSets = {", 1)[0]
    shared_conversion = bool(CONVERSION.search(shared_scope))
    for match in PART.finditer(statsets):
        pos = int(match[1])
        part = block_after(statsets, match.end() - 1)
        label = re.search(r'^\t\t\tlabel = "([^"\\]+)",', part, re.MULTILINE)
        if not label:
            continue
        label = label[1]
        flags = direct_table(part, 3, "baseFlags") or ""
        if NO_HIT.search(part) or (pos != 1 and not re.search(r"^\s*attack = true,", flags, re.MULTILINE)):
            omitted.append(label)
            continue
        local = coeffs(direct_table(part, 3, "levels"))
        # Only the direct first stat set may inherit the main skill table.
        # Secondary components need their own explicit ranked coefficients.
        values = {**primary, **local} if pos == 1 else local
        levels = supported_levels(values)
        if not levels:
            omitted.append(label)
            continue
        row = {
            "label": label, "levels_bps": levels,
            "converts_damage": shared_conversion or bool(CONVERSION.search(part)),
        }
        conversion = verified_conversion(raw_sets, pos, label, part, shared_conversion)
        if conversion is not None:
            row["physical_conversion_bps"] = conversion
        dual = verified_dual_damage(raw_sets, pos, label, part)
        if dual is not None:
            row["dual_each_hand_bps"] = dual
        parts.append(row)
    return parts, omitted


def export(catalog, archive):
    actions, hashes = po_actions(archive)
    with tarfile.open(ROOT.parent / "My build/poe2-data/source_snapshot.tar.gz", "r:gz") as src:
        raw = read_member(src, "rep-skills.min.json")
    assert hashlib.sha256(raw).hexdigest() == "39ca1cded54ea2d097faceb079451169d8ddfdbcd13c4f19d9a7c81806ad267b"
    raw_actions = json.loads(raw)
    db_file = catalog / "skill-gems.sqlite"
    manifest = json.loads((catalog / "manifest.json").read_text())
    source_hash = hashlib.sha256(db_file.read_bytes()).hexdigest()
    if source_hash != manifest["files"]["skill-gems.sqlite"]:
        raise ValueError("ordered catalog checksum mismatch")
    out = {}
    with sqlite3.connect(db_file.resolve().as_uri() + "?mode=ro&immutable=1", uri=True) as db:
        for gem_id, name, detail_json in db.execute("SELECT id,name,detail_json FROM entries ORDER BY id"):
            detail = json.loads(detail_json)
            kind = (detail.get("state"), gem_id.split("/")[-1])
            if kind[0] != "released" or not kind[1].startswith("SkillGem"):
                continue
            # One unambiguous active action. Inbuilt triggers, proxy, minion,
            # dual-only and shapeshift contexts are not silently reclassified.
            effects = []
            for effect in detail.get("effects", []):
                types = set(effect.get("types", []))
                if {"Attack", "Hit"} <= types and not types & UNMODELED_ACTION:
                    effects.append(effect)
            if len(effects) != 1:
                continue
            effect = effects[0]
            key = effect["id"]
            if key not in actions:
                continue
            file, body = actions[key]
            raw_weapons = direct_table(body, 1, "weaponTypes")
            if raw_weapons is None:
                continue
            weapons = {w for w, flag in WEAPON_TYPE.findall(raw_weapons) if flag == "true"}
            supported = sorted({SUPPORTED_TYPES[w] for w in weapons & SUPPORTED_TYPES.keys()})
            if not supported:
                continue
            parts, omitted = reviewed_parts(body, raw_actions.get(key, {}).get("stat_sets") or [])
            if not parts or len({p["label"] for p in parts}) != len(parts):
                continue
            out[gem_id] = {
                "name": name, "effect_id": key, "file": file, "weapon_categories": supported,
                "skill_types": sorted(set(effect["types"])), "parts": parts, "omitted_parts": omitted,
                "weapon_hint": "Select a verified main-hand weapon in the active set: " + ", ".join(supported) + ".",
            }
    return {
        "schema": 1, "source": "PathOfBuilding-PoE2 v0.26.0 + pinned RePoE 1.0.0.4 skills",
        "skills_sqlite_sha256": source_hash, "pob_sha256": hashes, "rows": out,
    }


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--pob-archive", type=Path, default=ROOT.parent / "My build/skill-editor/pob-skill-sources.tar.gz")
parser.add_argument("--catalog", type=Path, default=ROOT / "data/poe2-1.0.0.4-native-seed-v1")
parser.add_argument("--check", action="store_true")
if __name__ == "__main__":
    args = parser.parse_args()
    result = export(args.catalog, args.pob_archive)
    dest = ROOT / "crates/calc/src/weapon-attack-data.json"
    raw = json.dumps(result, sort_keys=True, ensure_ascii=False, separators=(",", ":")) + "\n"
    if args.check:
        if dest.read_text() != raw:
            raise SystemExit("weapon attack catalog differs from pinned input replay")
    else:
        dest.write_text(raw)
    print(f"{len(result['rows'])} exact gems · {sum(len(v['parts']) for v in result['rows'].values())} verified hit components")

    print(sum("dual_each_hand_bps" in p for v in result["rows"].values() for p in v["parts"]), "independently verified both-hand components")

    print(sum("physical_conversion_bps" in p for v in result["rows"].values() for p in v["parts"]), "independently verified Physical conversion components")
