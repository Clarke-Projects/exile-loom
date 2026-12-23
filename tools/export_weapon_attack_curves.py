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


def coeffs(levels, upper_bps=1_000_000):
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
        if bps == bps.to_integral_value() and 0 < bps <= upper_bps and 1 <= level <= 40:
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


def verified_conversion(raw_sets, pos, label, part, shared_conversion, *, additive_constants=False):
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
    if len(relevant) != len(values) or len(lua) != len(keys):
        return None
    if additive_constants:
        # The loaded child's alternate often uses two independent PoB
        # constant entries (e.g. 80 + 20) for one exact RePoE 100% stat.
        if any(stat.get("type") != "constant" for stat in relevant):
            return None
        aggregate = {}
        for key, amount in lua:
            aggregate[key] = aggregate.get(key, 0) + int(amount)
    elif len(lua) != len(values):
        return None
    else:
        aggregate = {key: int(n) for key, n in lua}
    if values != aggregate:
        return None
    if any(not isinstance(n, int) or not 1 <= n <= 100 for n in values.values()) or sum(values.values()) > 100:
        return None
    return {CONVERT_IDS[key]: n * 100 for key, n in values.items()}


def melee_area_channel_scope(body, raw, effect, parts):
    """Single published primary hit only; never infer scope for secondary hits."""
    needed = {"Attack", "Hit", "Melee", "Area", "Channel", "Sustained", "ConsumesCoating", "CreatesSandDisk", "InteractsWithElementalGround"}
    active = raw.get("active_skill") or {}
    if not needed <= set(effect.get("types", [])) or not needed <= set(active.get("types", [])):
        return False
    if not active.get("is_manually_casted") or active.get("is_skill_totem"):
        return False
    sets = raw.get("stat_sets") or []
    if not sets or len(parts) != 1 or sets[0].get("id") != effect.get("id") or sets[0].get("label"):
        return False
    lua_sets = direct_table(body, 1, "statSets") or ""
    first = next(PART.finditer(lua_sets), None)
    if first is None or int(first[1]) != 1:
        return False
    primary = block_after(lua_sets, first.end() - 1)
    if f'label = "{parts[0]["label"]}",' not in primary:
        return False
    return any(
        stat.get("id") == "is_area_damage" and stat.get("type") == "implicit" and stat.get("value") == 1
        for stat in sets[0].get("static", {}).get("stats", [])
    )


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


MAX_CROSSBOW_BPS = 2_000_000  # Plasma Blast's exact level-40 coefficient is 150.22×.


def ranked_crossbow_pair(detail, gem, actions, raw_actions):
    # The native catalog and RePoE must grant the same two IDs. Roles come from
    # their explicit tags and manual-use flags, never spelling/suffix heuristics.
    if "Crossbow" not in detail.get("cutting", []) or not gem:
        return None
    effects = detail.get("effects", [])
    ids = {e["id"] for e in effects}
    if len(effects) != 2 or set(gem.get("grants_skills", [])) != ids:
        return None
    roles = {}
    for effect in effects:
        key = effect["id"]
        raw = raw_actions.get(key, {}).get("active_skill") or {}
        types = set(effect.get("types", []))
        if types != set(raw.get("types", [])) or key not in actions:
            return None
        if not {"Attack", "Hit"} <= types or types & UNMODELED_ACTION:
            return None
        if "CrossbowAmmoSkill" in types and "CrossbowSkill" not in types and raw.get("is_manually_casted") is True:
            role = "load"
        elif "CrossbowSkill" in types and "CrossbowAmmoSkill" not in types and raw.get("is_manually_casted") is False:
            role = "fire"
        else:
            return None
        _, body = actions[key]
        declared = direct_table(body, 1, "weaponTypes") or ""
        if {w for w, flag in WEAPON_TYPE.findall(declared) if flag == "true"} != {"Crossbow"} or role in roles:
            return None
        roles[role] = effect
    if roles.keys() != {"load", "fire"}:
        return None
    return roles["load"], roles["fire"]


def reviewed_loaded_parts(body, raw_sets):
    # Child-shot RePoE rows contain explicit ranked damage multipliers, including
    # ranks where the generated PoB export leaves baseMultiplier blank. Match all
    # ranked values that PoB does supply; never inherit a coefficient for an
    # explosion, beam or second projectile that lacks its own exact row.
    sets = direct_table(body, 1, "statSets") or ""
    primary = coeffs(direct_table(body, 1, "levels"), MAX_CROSSBOW_BPS)
    shared = body.split("\n\tstatSets = {", 1)[0]
    shared_conversion = bool(CONVERSION.search(shared))
    verified, omitted = [], []
    raw_labels = [r["label"][1] if r.get("label") else str(i) for i, r in enumerate(raw_sets, 1)]
    for match in PART.finditer(sets):
        pos = int(match[1])
        part = block_after(sets, match.end() - 1)
        title = re.search(r'^\t\t\tlabel = "([^"\\]+)",', part, re.MULTILINE)
        if not title or pos > len(raw_sets) or title[1] != raw_labels[pos - 1]:
            continue
        label = title[1]
        flags = direct_table(part, 3, "baseFlags") or ""
        raw = raw_sets[pos - 1]
        if NO_HIT.search(part) or not re.search(r"^\s*attack = true,", flags, re.MULTILINE):
            continue
        native = {}
        for rank, record in raw["per_level"].items():
            percent = record.get("damage_multiplier")
            if type(percent) is int and 0 < percent * 100 <= MAX_CROSSBOW_BPS:
                native[int(rank)] = percent * 100
        local = coeffs(direct_table(part, 3, "levels"), MAX_CROSSBOW_BPS)
        pob = {**primary, **local} if pos == 1 else local
        if not pob or any(native.get(rank) != value for rank, value in pob.items()):
            continue
        # Exact missing rows stay null; an isolated hole must not erase the
        # independently verified values on either side.
        if len(native) < 20:
            continue
        levels = [native.get(rank) for rank in range(1, 41)]
        component = {
            "label": label, "levels_bps": levels,
            "converts_damage": shared_conversion or bool(CONVERSION.search(part)),
            "agreed_pob_ranks": len(pob),
        }
        conversion = verified_conversion(
            raw_sets, pos, label, part, shared_conversion, additive_constants=True,
        )
        if conversion is not None:
            component["physical_conversion_bps"] = conversion
        verified.append(component)
    supported = {part["label"] for part in verified}
    omitted.extend(label for label in raw_labels if label not in supported)
    return verified, omitted


def verified_dual_only_parts(effect, body, raw_action, parts):
    """Match the exact dual-only tag and each retained part's ranked hit and hand rule."""
    native = raw_action.get("active_skill") or {}
    types = set(effect.get("types", []))
    if not {"DualWieldOnly", "Attack", "Melee", "Hit"} <= types:
        return []
    if types != set(native.get("types", [])) or native.get("is_manually_casted") is not True:
        return []
    rules = direct_table(body, 1, "skillTypes")
    # PoB emits skillTypes as an inline table, so match the exact enum token.
    if rules is None or not re.search(r"\[SkillType\.DualWieldOnly\] = true\b", rules):
        return []
    raw_sets = raw_action.get("stat_sets") or []
    verified = []
    for part in parts:
        if "dual_each_hand_bps" not in part:
            continue
        matching = [row for row in raw_sets if row.get("label") and row["label"][1] == part["label"]]
        if len(matching) != 1:
            continue
        rows = matching[0]["per_level"]
        if not all(
            isinstance(native_percent := rows.get(str(rank), {}).get("damage_multiplier"), int)
            and native_percent * 100 == bps
            for rank, bps in enumerate(part["levels_bps"], start=1)
        ):
            continue
        verified.append(part)
    return verified


def apply_verified_client_neutral_ranks(rows, raw_actions):
    """Fill only independently attested exact omitted ranks, not default values."""
    source = (ROOT / "sources/client-crossbow-neutral-ranks-27491293.json").read_bytes()
    proof_sha = hashlib.sha256(source).hexdigest()
    if proof_sha != "6cf313274f313064d1212f68b7783ad50cf16cf432730874671e25d7b89c767f":
        raise ValueError("Pinned client rank proof checksum mismatch")
    proof = json.loads(source)
    if proof["schema"] != 1 or len(proof["proofs"]) != 5:
        raise ValueError("Wrong pinned client rank proof schema or count")
    for item in proof["proofs"]:
        effect, statset, label, rank = (item[k] for k in ("effect", "statset", "label", "rank"))
        matching = [r for r in rows.values() if r["effect_id"] == effect and "ammunition_load_effect_id" in r]
        if len(matching) != 1 or item["base_multiplier"] != 0:
            raise ValueError(f"Exact loaded-shot proof missing: {effect}")
        parts = [p for p in matching[0]["parts"] if p["label"] == label]
        sets = [p for p in raw_actions[effect]["stat_sets"] if p["id"] == statset and p.get("label") and p["label"][1] == label]
        if len(parts) != 1 or len(sets) != 1:
            raise ValueError(f"Exact statset proof missing: {effect}/{statset}")
        part = parts[0]
        record = sets[0]["per_level"].get(str(rank))
        levels = part["levels_bps"]
        if record is None or "damage_multiplier" in record or len(levels) != 40 or levels[rank - 1] is not None or levels.count(None) != 1:
            raise ValueError(f"Expected one independently attested omitted rank: {effect}/{rank}")
        # Raw client's signed additive basis-point multiplier is exactly 0;
        # validate the entire reconstructed 40-rank vector against the raw
        # table's independent digest, not adjacent-rank interpolation.
        levels[rank - 1] = 10000 + item["base_multiplier"]
        actual_sha = hashlib.sha256(json.dumps(levels, separators=(",", ":")).encode()).hexdigest()
        if actual_sha != item["vector_bps_sha256"]:
            raise ValueError(f"Client vector differs from pinned export: {effect}")
        part["client_verified_ranks"] = [rank]
    return proof_sha


def export(catalog, archive, repoe_archive):
    actions, hashes = po_actions(archive)
    with tarfile.open(repoe_archive, "r:gz") as src:
        raw = read_member(src, "rep-skills.min.json")
        gems = read_member(src, "rep-skill_gems.min.json")
    assert hashlib.sha256(raw).hexdigest() == "39ca1cded54ea2d097faceb079451169d8ddfdbcd13c4f19d9a7c81806ad267b"
    assert hashlib.sha256(gems).hexdigest() == "f123f38a9aad62c1836d90b57a8b0290ff047dd8169fca370e5a7618d936f1a8"
    raw_actions = json.loads(raw)
    raw_gems = json.loads(gems)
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
            # shapeshift and unverified dual-only contexts are not reclassified.
            effects = []
            for effect in detail.get("effects", []):
                types = set(effect.get("types", []))
                blocked = types & UNMODELED_ACTION
                if {"Attack", "Hit"} <= types and (
                    not blocked
                    or (blocked == {"DualWieldOnly"} and detail.get("tier") and detail.get("cutting"))
                ):
                    effects.append(effect)
            pair = ranked_crossbow_pair(detail, raw_gems.get(gem_id), actions, raw_actions)
            if pair is None and (len(effects) != 1 or any("CrossbowAmmoSkill" in e.get("types", []) for e in effects)):
                continue
            loader, effect = pair if pair is not None else (None, effects[0])
            key = effect["id"]
            if key not in actions:
                continue
            file, body = actions[key]
            dual_only = "DualWieldOnly" in effect.get("types", [])
            raw_weapons = direct_table(body, 1, "weaponTypes")
            if raw_weapons is None:
                continue
            weapons = {w for w, flag in WEAPON_TYPE.findall(raw_weapons) if flag == "true"}
            supported = sorted({SUPPORTED_TYPES[w] for w in weapons & SUPPORTED_TYPES.keys()})
            if dual_only:
                # Model ordinary one-handed pairs, not special equip rules.
                supported = [category for category in supported if category.startswith("One Hand ")]
            if not supported:
                continue
            raw_sets = raw_actions.get(key, {}).get("stat_sets") or []
            if loader is not None:
                parts, omitted = reviewed_loaded_parts(body, raw_sets)
            else:
                parts, omitted = reviewed_parts(body, raw_sets)
            if dual_only:
                verified = verified_dual_only_parts(effect, body, raw_actions.get(key, {}), parts)
                omitted.extend(part["label"] for part in parts if part not in verified)
                parts = verified
            if not parts or len({p["label"] for p in parts}) != len(parts):
                continue
            out[gem_id] = {
                "name": name, "effect_id": key, "file": file, "weapon_categories": supported,
                "skill_types": sorted(set(effect["types"])), "parts": parts, "omitted_parts": omitted,
                "weapon_hint": "Select a verified main-hand weapon in the active set: " + ", ".join(supported) + ".",
            }
            if loader is None and not dual_only and melee_area_channel_scope(
                body, raw_actions.get(key, {}), effect, parts,
            ):
                out[gem_id]["verified_primary_scope"] = "melee_area_channel"
            if dual_only:
                out[gem_id]["requires_dual_wield"] = True
                out[gem_id]["weapon_hint"] = (
                    "Equip two verified one-handed melee weapons of the same eligible class "
                    "in the active set: " + ", ".join(supported) + "."
                )
            if loader is not None:
                out[gem_id]["ammunition_load_effect_id"] = loader["id"]
    proof_sha = apply_verified_client_neutral_ranks(out, raw_actions)
    return {
        "schema": 1, "source": "PathOfBuilding-PoE2 v0.26.0 + pinned RePoE 1.0.0.4 skills + five exact local client rank proofs",
        "skills_sqlite_sha256": source_hash, "pob_sha256": hashes, "client_rank_proof_sha256": proof_sha, "rows": out,
    }


parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--pob-archive", type=Path, default=ROOT.parent / "My build/skill-editor/pob-skill-sources.tar.gz")
parser.add_argument("--catalog", type=Path, default=ROOT / "data/poe2-1.0.0.4-native-seed-v1")
parser.add_argument("--repoe-archive", type=Path, default=ROOT.parent / "My build/poe2-data/source_snapshot.tar.gz")
parser.add_argument("--check", action="store_true")
if __name__ == "__main__":
    args = parser.parse_args()
    result = export(args.catalog, args.pob_archive, args.repoe_archive)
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
