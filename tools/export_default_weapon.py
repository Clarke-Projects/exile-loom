#!/usr/bin/env python3
"""Replay ordinary weapon-granted actions, natural ranks, and hit coefficients."""

import argparse
import hashlib
import json
import re
import sqlite3
import tarfile
from decimal import ROUND_HALF_UP, Decimal
from pathlib import Path

from export_secondary_triggers import PIN_GEMS, PIN_SKILLS
from export_weapon_attack_curves import block_after, direct_table, po_actions
from source_archive import read_member

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "crates/calc/src/default-weapon-data.json"
SUPPLEMENT = ROOT / "tools/fixtures/pob-v0.26.0-default-weapon.tar.gz"
SUPPLEMENT_SHA256 = "23844bb8b2451810e0e1bcfb663a76e0038c9cd91107fec8c81372627ec9a84e"
LICENSE_SHA256 = "b61f62cf2b8e301ef2a4a3c5f7de9460fea53327edf9f260b7c746502fc6bf97"
POB_PINS = {
    "Gems.lua": "d9c7d090de75bb19af9b77a2aaf2ad89e5de6c36653a6e8fac894710013b702b",
    "ItemTools.lua": "013407e2e214189721889a01e5c796f80994700121578a8e7ab04ba9b2f135fe",
    "CharacterMeleeSkills.lua": "1ad8b4fdfbaa1d85e9e9c40f13a5fe63459de7afd14cbef936e6e3b8b5647d1a",
    "CalcSetup.lua": "725d5acde42bba832c5c4ae8e6a59caeb51195a5bb8a96ce0e0a638e5492b1c9",
    "bow.lua": "17f0e7357d55515142f371b0f9f1951b17d7f3fbc9dba8d9f49216dc5d477ab9",
    "mace.lua": "018460ccf2786d6db87573916d9a3e5af2c61868808fdd54bc83222b05b09f4f",
    "staff.lua": "a73f7109d2edac1c1c05554eedf5d2c268458b66dcfcf53fedcc28e77513106b",
}
# Exact reviewed ordinary main-hand combinations only. Pair-granted
# attacks, spear's offhand variant, swords/coating, and crossbow reload
# are deliberately not given this rule.
CLASSES = (
    ("Bow", "Bows", "Bow", "MeleeBowPlayer", "Quivers"),
    ("One Hand Mace", "One Hand Maces", "1HMace", "Melee1HMacePlayer", None),
    ("Two Hand Mace", "Two Hand Maces", "2HMace", "Melee2HMacePlayer", None),
    ("Warstaff", "Quarterstaves", "Quarterstaff", "MeleeQuarterstaffPlayer", None),
)
BAD = {
    "Buff", "Cooldown", "DualWieldOnly", "HasReservation", "Limit", "Triggered",
    "TriggeredByTrap", "InbuiltTrigger", "Minion", "UsedByProxy", "Sustained",
    "ConsumesCharges", "ConsumesCoating", "Channel", "CrossbowSkill", "Movement",
}


def named_table(src: str, key: str, indent: int) -> str:
    hit, = re.finditer(r"^" + "\t" * indent + r'\["' + re.escape(key) + r'"\] = \{', src, re.MULTILINE)
    return block_after(src, hit.end() - 1)


def rates(catalog: Path, manifest: dict, sources: dict) -> tuple[str, dict]:
    """Cross-check bare base hit fields and rate against PoB's exact item row."""
    db_path = catalog / "base-items.sqlite"
    checksum = hashlib.sha256(db_path.read_bytes()).hexdigest()
    if checksum != manifest["files"][db_path.name]:
        raise ValueError("Unexpected native base DB pin")
    base_files = {"Bows": "bow.lua", "One Hand Maces": "mace.lua",
                  "Two Hand Maces": "mace.lua", "Quarterstaves": "staff.lua"}
    parsed = {}
    for filename in set(base_files.values()):
        lua = sources[filename]
        parsed[filename] = {
            hit[1]: block_after(lua, hit.end() - 1)
            for hit in re.finditer(r'^itemBases\["([^"]+)"\] = \{', lua, re.MULTILINE)
        }
    approved = {}
    with sqlite3.connect(db_path.resolve().as_uri() + "?mode=ro&immutable=1", uri=True) as db:
        for cls, category, *_ in CLASSES:
            for item_id, packed in db.execute("SELECT id, detail_json FROM entries WHERE category=? ORDER BY id", (category,)):
                native = json.loads(packed)
                if native["state"] != "released" or native["implicits"] or native["grants"]:
                    continue
                props = native["properties"]
                lua = parsed[base_files[category]].get(item_id)
                if not lua:
                    continue
                field = "subType" if category == "Quarterstaves" else "type"
                if f'{field} = "{cls}"' not in lua:
                    continue
                p = re.search(r"weapon = \{.*PhysicalMin = (\d+), PhysicalMax = (\d+),.*AttackRateBase = ([.\d]+),", lua, flags=re.MULTILINE)
                if not p or not isinstance(ms := props.get("attack_time"), int) or not 100 <= ms <= 5000:
                    continue
                nlo, nhi = int(p[1]), int(p[2])
                hundredths = Decimal(p[3]) * 100
                if ([nlo, nhi] != [props.get("physical_damage_min"), props.get("physical_damage_max")]
                        or hundredths != (Decimal(100_000) / ms).quantize(Decimal(1), rounding=ROUND_HALF_UP)):
                    continue
                approved[item_id] = [category, ms, nlo, nhi, int(hundredths)]
    if {row[0] for row in approved.values()} != set(base_files):
        raise ValueError("A checked default weapon class is missing exact rate examples")
    return checksum, approved


def export(catalog: Path, pob: Path, repoe: Path, source: Path) -> dict:
    src_actions, hashes = po_actions(pob)
    if hashlib.sha256(source.read_bytes()).hexdigest() != SUPPLEMENT_SHA256:
        raise ValueError("Unexpected offline PoB supplement pin")
    sources = {}
    with tarfile.open(source, "r:gz") as supplemental:
        if sorted(supplemental.getnames()) != sorted((*POB_PINS, "LICENSE.md")):
            raise ValueError("Unexpected offline PoB supplement members")
        if hashlib.sha256(read_member(supplemental, "LICENSE.md")).hexdigest() != LICENSE_SHA256:
            raise ValueError("Unexpected upstream license pin")
        for filename, pin in POB_PINS.items():
            data = read_member(supplemental, filename)
            if hashlib.sha256(data).hexdigest() != pin:
                raise ValueError(f"{filename}: unexpected PoB pin")
            sources[filename] = data.decode()
    if any(fragment not in sources["CalcSetup.lua"] for fragment in (
        "for level = maxLevel, 1, -1 do",
        "levelRequirement <= characterLevel",
        "getGrantedSkillLevel(gemData, gemData.naturalMaxLevel, build.characterLevel)",
        "itemLib.getDefaultSkills(mainItem, offItem)",
    )):
        raise ValueError("Unexpected PoB default-rank selection")
    with tarfile.open(repoe, "r:gz") as src:
        bs = read_member(src, "rep-skills.min.json")
        bg = read_member(src, "rep-skill_gems.min.json")
    if (hashlib.sha256(bs).hexdigest(), hashlib.sha256(bg).hexdigest()) != (PIN_SKILLS, PIN_GEMS):
        raise ValueError("Unexpected RePoE pin")
    skills, gems = json.loads(bs), json.loads(bg)
    db_path = catalog / "skill-gems.sqlite"
    db_hash = hashlib.sha256(db_path.read_bytes()).hexdigest()
    manifest = json.loads((catalog / "manifest.json").read_text())
    if db_hash != manifest["files"][db_path.name]:
        raise ValueError("Unexpected native skill database pin")

    contracts = []
    with sqlite3.connect(db_path.resolve().as_uri() + "?mode=ro&immutable=1", uri=True) as db:
        for cls, category, suffix, action, offhand in CLASSES:
            canonical = f"Metadata/Items/Gem/SkillGemPlayerDefault{suffix}"
            pair = named_table(sources["CharacterMeleeSkills.lua"], cls, 1)
            any_hand = named_table(pair, "Any", 2)
            if re.findall(r'"([^"]+)"', any_hand) != [canonical]:
                raise ValueError(f"{canonical}: unexpected default action for weapon pairing")
            if '"Unarmed"' in pair or (offhand is not None and '"Quiver"' in pair):
                raise ValueError(f"{canonical}: explicit empty/offhand override")
            g = named_table(sources["Gems.lua"], f"Metadata/Items/Gems/SkillGemPlayerDefault{suffix}", 1)
            expected = (f'gameId = "{canonical}"', f'grantedEffectId = "{action}"',
                        "naturalMaxLevel = 20", "reqStr = 0", "reqDex = 0", "reqInt = 0", "Tier = 0")
            if not all(token in g for token in expected) or gems[canonical]["grants_skills"] != [action]:
                raise ValueError(f"{canonical}: unexpected provider or natural rank cap")
            raw, = db.execute("SELECT detail_json FROM entries WHERE id=?", (canonical,)).fetchone()
            detail = json.loads(raw)
            native, = detail["effects"]
            flags = set(native["types"])
            if (detail["state"] != "released" or detail["cutting"] or native["id"] != action
                    or not {"Attack", "Hit"} <= flags or flags & BAD):
                raise ValueError(f"{canonical}: unsupported native behavior")
            re_skill = skills[action]
            ss, = re_skill["stat_sets"]
            if (ss["id"] != action or not re_skill["active_skill"]["is_manually_casted"]
                    or re_skill["active_skill"]["is_skill_totem"]
                    or flags != set(re_skill["active_skill"]["types"])
                    or re_skill["static"]["costs"] != {"Mana": 0}
                    or any(name in re_skill["static"] for name in (
                        "attack_speed_multiplier", "additional_attack_time", "cooldown", "stored_uses"
                    ))):
                raise ValueError(f"{canonical}: unmatched native / RePoE scope")
            file, lua = src_actions[action]
            if "fromItem = true" not in lua or "attack = true" not in lua:
                raise ValueError(f"{canonical}: PoB lacks default attack ownership")
            level_tables = direct_table(lua, 1, "levels")
            ranks = []
            for rank in range(1, 21):
                row = re.search(rf"\[{rank}\] = \{{ (.*) \}},", level_tables)
                if (row is None or re.search(r"cooldown|storedUses|attackSpeedMultiplier|additionalAttackTime", row[1])
                        or "cost = { Mana = 0, }" not in row[1]):
                    raise ValueError(f"{canonical}/{rank}: unreviewed speed/cost")
                req = re.search(r"levelRequirement = (\d+),", row[1])
                mul = re.search(r"baseMultiplier = ([\d.]+),", row[1])
                raw_mul = ss["per_level"][str(rank)].get("damage_multiplier")
                if req is None or (mul is None and (raw_mul is not None or rank != 1)):
                    raise ValueError(f"{canonical}/{rank}: unverified rank")
                pob_bps = int(Decimal(mul[1]) * 10000) if mul else 10000
                if pob_bps != (100 if raw_mul is None else raw_mul) * 100:
                    raise ValueError(f"{canonical}/{rank}: different attack hit coefficient")
                ranks.append([int(req[1]), pob_bps])
            if ranks != sorted(ranks) or ranks[0][0] != 0:
                raise ValueError(f"{canonical}: rank thresholds not ordered")
            contracts.append({"gem": canonical, "action": action, "category": category,
                              "allowed_offhand": offhand, "ranks": ranks,
                              "poB_file": file, "poB_sha256": hashes[file]})
    base_hash, aps = rates(catalog, manifest, sources)
    return {
        "contracts": contracts, "pob_source_sha256": POB_PINS, "skills_sqlite_sha256": db_hash,
        "offline_pob_supplement_sha256": SUPPLEMENT_SHA256,
        "base_sqlite_sha256": base_hash, "ordinary_weapon_base_aps": aps,
    }


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--catalog", type=Path, required=True)
    p.add_argument("--pob-archive", type=Path, required=True)
    p.add_argument("--pob-source-archive", type=Path, default=SUPPLEMENT)
    p.add_argument("--repoe-archive", type=Path, required=True)
    p.add_argument("--check", action="store_true")
    args = p.parse_args()
    result = json.dumps(export(args.catalog, args.pob_archive, args.repoe_archive, args.pob_source_archive),
                        sort_keys=True, separators=(",", ":")) + "\n"
    if args.check:
        if result != OUT.read_text():
            raise SystemExit("Pinned default attack evidence differs")
    else:
        OUT.write_text(result)
    print("Ordinary default weapon attacks: 4 providers, 80 natural ranks, 48 exact weapon rates verified")


if __name__ == "__main__":
    main()
