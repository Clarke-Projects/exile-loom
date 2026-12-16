#!/usr/bin/env python3
"""Extract reviewed PoB2 0.26.0 minion defence inputs, not final build totals.

Pass a directory with the original named Lua files from the pinned release.
Other templates, unreviewed defensive mods, and the Demon Magus actor are
intentionally excluded; the runtime marks unknowns rather than guessing.
"""
import argparse
import hashlib
import json
import re
from pathlib import Path

PINS = {
    "Minions.lua": "e7179200509d57cc16bcea700ac8ded80514daff740293ef079d901045ab74d3",
    "Misc.lua": "def98979b468675900a4a1c1fd0f9fb2198cae590a7430c47d4996ff15e608d4",
    "Data.lua": "7f49fba3ad9b3a3806dcfa1e1a18fb5b6febf5c84a68dad15566fa3d4989403c",
    "CalcActiveSkill.lua": "6fbbb67e87f84b497f70211530335f1e576d4b8865d30de01bd1f8d4d8abfee1",
    "CalcSetup.lua": "725d5acde42bba832c5c4ae8e6a59caeb51195a5bb8a96ce0e0a638e5492b1c9",
    "CalcPerform.lua": "fd691bf2e5de73a1ee2bcc01031c438ae6bc946f4e1a028458c832555bbf5efd",
    "CalcDefence.lua": "b636397f2f2e5d03130240bf18df2c420b618cd914f5f9fb5024e51f1f38b6f6",
}

PREFIX = "Metadata/Items/Gem/SkillGem"
ACTORS = {
    "SkeletalBrute": "RaisedSkeletonBrute",
    "SkeletalFrostMage": "RaisedSkeletonFrostMage",
    "AscendancySummonInfernalHound": "SummonedHellhound",
}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", type=Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    source = {}
    for filename, pin in PINS.items():
        raw = (args.inputs / filename).read_bytes()
        if hashlib.sha256(raw).hexdigest() != pin:
            raise ValueError(f"{filename} does not match PoB2 v0.26.0")
        source[filename] = raw.decode()

    def table(key):
        raw = re.search(rf"^data\.{key} = \{{([^}}]+)\}}", source["Misc.lua"], re.M)[1]
        return [int(x) for x in raw.split(",") if x.strip()]

    levels = table("minionLevelTable")
    data = {
        "schema": 1,
        "catalog": "1.0.0.4",
        "source": "Path of Building Community PoE2 v0.26.0",
        "sha256": PINS,
        "base_resistance_cap": int(re.search(r'\["base_maximum_all_resistances_%"\] = (\d+)', source["Misc.lua"])[1]),
        "maximum_resistance_cap": int(re.search(r"MaxResistCap = (\d+)", source["Data.lua"])[1]),
        "actor_levels": levels,
        "ally_life": [table("monsterAllyLifeTable")[i - 1] for i in levels],
        "armour": [table("monsterArmourTable")[i - 1] for i in levels],
        "evasion": [table("monsterEvasionTable")[i - 1] for i in levels],
        "actors": {},
    }
    for gem, actor in ACTORS.items():
        block = re.search(r'^minions\["' + actor + r'"\] = \{(.*?)^\}', source["Minions.lua"], re.S | re.M)[1]
        mods = re.search(r"modList = (.*)", block, re.S)[1]
        # The only real modifier on these three source rows is Brute's stun
        # buildup (irrelevant to the exposed defence/resistance/life stats).
        expected_mods = ["EnemyHeavyStunBuildup"] if actor == "RaisedSkeletonBrute" else []
        if re.findall(r'^[ \t]*mod\("([^"]+)"', mods, re.M) != expected_mods:
            raise ValueError(f"Unreviewed intrinsic modifier for {actor}")

        def field(name, default=None):
            m = re.search(rf"^\s*{name} = ([\d.-]+),", block, re.M)
            if m:
                return float(m[1])
            if default is not None:
                return default
            raise ValueError(f"Required stat {name} absent for {actor}")

        data["actors"][PREFIX + gem] = {
            "id": actor,
            "life_factor": field("life"),
            "life_to_es": field("energyShield", 0),
            # Defaults are the explicit CalcPerform.lua multipliers.
            "armour_factor": field("armour", 1),
            "evasion_factor": field("evasion", 1),
            "base_resistances": [field(k + "Resist") for k in ("fire", "cold", "lightning", "chaos")],
            "base_life_regen": 0,
        }
    out = Path(__file__).resolve().parents[1] / "assets/preview/minion-defence-inputs.json"
    payload = json.dumps(data, ensure_ascii=False, indent=2) + "\n"
    if args.check:
        if out.read_text() != payload:
            raise ValueError("Pinned minion defence extract is stale")
    else:
        out.write_text(payload)


if __name__ == "__main__":
    main()
