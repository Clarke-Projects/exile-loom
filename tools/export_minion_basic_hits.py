#!/usr/bin/env python3
"""Project four reviewed basic attacks from pinned PoB2 v0.26.0 sources."""
import argparse
import hashlib
import json
import math
import re
from pathlib import Path

OUT = Path(__file__).resolve().parents[1] / "crates/calc/src/minion-extra-basic.json"
PINS = {
    "Minions.lua": "e7179200509d57cc16bcea700ac8ded80514daff740293ef079d901045ab74d3",
    "Misc.lua": "def98979b468675900a4a1c1fd0f9fb2198cae590a7430c47d4996ff15e608d4",
    "minion.lua": "cb506cc85bb26364f7d44bec522ace7dfe2e82d1bdb02340fd8468dffbf61ccd",
    "act_int.lua": "3b56617bca91bb4b656bd8db25e9ed1bdd53cc8828cf2c8cfe214b06b0f5c666",
    "act_dex.lua": "dc44a042b5979f89d3c7fc791000324af0cbb4578d2c45d34e334b3f509559e1",
}
ROWS = (
    ("Raise Zombie", "act_int.lua", "RaiseZombiePlayer", "RaisedZombie", "MinionMeleeStep",
     ("Metadata/Items/Gems/SkillGemRaiseZombie", "RaiseZombiePlayer", "Raised Zombie"),
     (), "Normal zombie only; Empowered zombies are not estimated."),
    ("Skeletal Sniper", "act_int.lua", "SummonSkeletalSnipersPlayer", "RaisedSkeletonSniper", "MinionMeleeBow",
     ("Metadata/Items/Gems/SkillGemSkeletalSniper", "Metadata/Items/Gems/SkillGemSkeletalWarrior", "SummonSkeletalSnipersPlayer"),
     (), "Basic projectile only; excludes the gas arrow command."),
    ("Rhoa Companion", "act_dex.lua", "RhoaMountPlayer", "SummonedRhoa", "MinionMelee",
     ("Metadata/Items/Gems/SkillGemRhoaMount", "RhoaMountPlayer", "Rhoa Mount"),
     (), "Unridden companion only; the mounted character does not inherit this attack."),
    ("Bone Crawler", "act_int.lua", "UnearthPlayer", "UnearthBoneConstruct", "MinionMelee",
     ("Bone Construct",), ("StunDuration",),
     "One Unearth minion's basic attack; distinct from the player's spell hit and the minion's special actions."),
)


def field(text: str, pattern: str) -> str:
    m = re.search(pattern, text, re.MULTILINE | re.DOTALL)
    if m is None:
        raise ValueError(f"Unable to read reviewed PoB field: {pattern}")
    return m[1]


def block(text: str, table: str, key: str) -> str:
    return field(text, rf'^{table}\["{re.escape(key)}"\] = \{{(.*?)^\}}')


def names(text: str, field_name: str) -> list[str]:
    return re.findall(r'"([^"]+)"', field(text, rf"^\s*{field_name} = \{{([^}}]*)\}}"))


def scalar(text: str, key: str) -> float:
    return float(field(text, rf"^\s*{key} = ([\d.]+),$"))


def project(root: Path) -> dict:
    src = {}
    for filename, pin in PINS.items():
        raw = (root / filename).read_bytes()
        if hashlib.sha256(raw).hexdigest() != pin:
            raise ValueError(f"Pinned PoB2 v0.26.0 SHA-256 mismatch: {filename}")
        src[filename] = raw.decode("utf-8")
    curve = [int(x) for x in field(src["Misc.lua"], r"^data\.minionLevelTable\s*=\s*\{([^}]+)\}").split(",") if x.strip()]
    base = [float(x) for x in field(src["Misc.lua"], r"^data\.monsterAllyDamageTable\s*=\s*\{([^}]+)\}").split(",") if x.strip()]
    rows = {}
    for name, file, grant, actor, basic, aliases, mods, note in ROWS:
        if names(block(src[file], "skills", grant), "minionList") != [actor]:
            raise ValueError(f"Changed exact player skill → minion join: {grant}")
        definition = block(src["Minions.lua"], "minions", actor)
        if names(definition, "skillList")[0] != basic:
            raise ValueError(f"Changed exact minion → basic action join: {actor}")
        if tuple(re.findall(r'^\s*mod\("([^"]+)"', definition, re.MULTILINE)) != mods:
            raise ValueError(f"Unreviewed intrinsic modifier: {actor}")
        action = block(src["minion.lua"], "skills", basic)
        if field(action, r'^\s*name = "([^"]+)",') != "Basic Attack" or "[SkillType.Attack] = true" not in action:
            raise ValueError(f"Not a verified basic attack: {basic}")
        factor, spread = scalar(definition, "damage"), scalar(definition, "damageSpread")

        def damage(level: int, factor: float, spread: float) -> list[float]:
            # Same reviewed ally physical weapon roll used for the pinned
            # Brute, Reaver, Warrior and Hound raw attacks; no server timing.
            center = math.floor(base[level - 1]) * factor
            return [math.floor(center * (1 - spread) + 1e-10),
                    math.floor(center * (1 + spread) + 1e-10), 1]

        rows[name] = {
            "name": "Basic Attack", "aliases": aliases, "actor": actor,
            "action": basic, "attack": True, "crit": scalar(definition, "critChance"),
            "seconds": scalar(definition, "attackTime"),
            "note": note, "levels": {i: damage(level, factor, spread) for i, level in enumerate(curve, 1)},
        }
    return {"schema": 1, "source": "PathOfBuilding-PoE2 v0.26.0", "sha256": PINS, "rows": rows}


def main() -> None:
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("sources", type=Path, help="directory with the five named, unmodified Lua source files")
    cli.add_argument("--verify", action="store_true")
    args = cli.parse_args()
    output = json.dumps(project(args.sources), ensure_ascii=False, separators=(",", ":")) + "\n"
    if args.verify:
        if OUT.read_text(encoding="utf-8") != output:
            raise SystemExit("Pinned additional minion basic hits are stale")
    else:
        OUT.write_text(output, encoding="utf-8")


if __name__ == "__main__":
    main()
