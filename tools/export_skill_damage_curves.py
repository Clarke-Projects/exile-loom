#!/usr/bin/env python3
"""Mirror verified RePoE spell-hit curves into calc without exporting DPS."""
import argparse
import hashlib
import json
import re
import tarfile
from pathlib import Path

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--check", action="store_true", help="Fail if the bundled curves differ.")
args = parser.parse_args()
root = Path(__file__).resolve().parents[1]
web = root.parent / "My build"
data = (web / "skill-editor/skill-damage.json").read_bytes()
value = json.loads(data)
with tarfile.open(web / "poe2-data/source_snapshot.tar.gz", "r:gz") as src:
    upstream = src.extractfile("rep-skills.min.json")
    assert upstream, "Missing RePoE pinned skill data"
    source_bytes = upstream.read()
    gem_source = src.extractfile("rep-skill_gems.min.json")
    assert gem_source, "Missing RePoE pinned gem grant data"
    gem_bytes = gem_source.read()
    assert hashlib.sha256(gem_bytes).hexdigest() == "f123f38a9aad62c1836d90b57a8b0290ff047dd8169fca370e5a7618d936f1a8"
    archived_gems = json.loads(gem_bytes)
    digest = hashlib.sha256(source_bytes).hexdigest()
assert value["version"] == "1.0.0.4" and value["schema"] == 1
assert value["sourceSHA256"] == digest, "The browser export has different RePoE provenance"
# Named native rows must agree with the exact source's set identity, type,
# area flag, base crit (where recorded), and full numerical level curve.
reviewed_path = root / "crates/calc/src/reviewed-spell-components.json"
reviewed = json.loads(reviewed_path.read_bytes())
archived_skills = json.loads(source_bytes)
verified_components = 0
for gem, profile in reviewed.items():
    curve = value["rows"][gem]
    action = archived_skills[profile["action"]]
    active = action["active_skill"]
    assert curve["skill"] == profile["action"]
    gem_grant = archived_gems[gem]
    assert gem_grant["base_item"]["release_state"] == "released"
    assert gem_grant["grants_skills"] == [profile["action"]]
    assert (gem_grant.get("crafting_level") or 0) > 0
    assert active["is_manually_casted"] and {"Spell", "Hit"} <= set(active["types"])
    assert not set(active["types"]) & {"Triggered", "InbuiltTrigger", "UsedByProxy", "MinionSkill"}
    for index, (entry, part, raw) in enumerate(
        zip(profile["components"], curve["parts"], action["stat_sets"], strict=True), 1
    ):
        label = raw.get("label")
        assert entry["id"] == raw["id"] and entry["label"] == (label[0] if label else raw["id"])
        assert part["label"] == ("Base hit" if len(action["stat_sets"]) == 1 else f"Stat set {index}")
        assert entry.get("hidden", False) == (label is not None and not label[2])
        assert label is None or label[2] == label[3]
        flags = {s["id"]: s.get("value", 1) for s in raw.get("static", {}).get("stats", [])}
        assert part["area"] == (flags.get("is_area_damage") == 1)
        assert "tooltip" not in part or entry.get("condition") == "child-projectile"
        source_crit = raw.get("static", {}).get("crit_chance")
        assert entry.get("crit") == (source_crit / 100 if source_crit is not None else None)
        typ = part["type"]
        stat_key = f"spell_minimum_base_{typ}_damage\nspell_maximum_base_{typ}_damage"
        levels = {
            level: list(map(int, match.groups()))
            for level, row in raw["per_level"].items()
            if (match := re.fullmatch(
                r"Deals (\d+) to (\d+) \[(?:[^\]]+\|)?\w+\] Damage",
                row["stat_text"].get(stat_key, ""),
            ))
        }
        assert part["levels"] == levels, f"{entry['id']} hit range drift"
        if entry.get("condition") == "fire-infusion":
            assert "consumes] a [fire] [elementalinfusion|infusion]" in active["description"].casefold()
            assert any("firebolt" in text.casefold() for text in [active["description"], entry["label"]])
        elif entry.get("condition") == "channel-stage-unmodeled":
            assert "Channel" in active["types"]
            assert flags["volcano_initial_explosion_damage_+%_final_per_additional_stage"] > 0
        elif entry.get("condition") == "projectile-contact-unmodeled":
            assert "Projectile" in active["types"] and "Projectiles" == entry["label"]
            assert flags["volcano_fires_projectiles_every_x_ms"] > 0
        elif entry.get("condition") in {
            "contact", "seed-detonation", "child-projectile", "delayed-detonation", "terrain-contact"
        }:
            phrase = {
                "contact": "destroyed when enemies touch",
                "seed-detonation": "causes the seed to explode",
                "child-projectile": "does not [hit] enemies",
                "delayed-detonation": "duration ends",
                "terrain-contact": "colliding with terrain",
            }[entry["condition"]]
            assert phrase in active["description"].casefold()
        else:
            assert entry.get("condition") is None
        verified_components += 1
print(f"{verified_components} named native component curves match pinned raw RePoE")
minions = json.loads((web / "skill-editor/minion-data.json").read_bytes())
assert minions["source"] == "PathOfBuilding-PoE2 v0.26.0" and minions["schema"] == 1
with tarfile.open(web / "skill-editor/pob-skill-sources.tar.gz", "r:gz") as src:
    upstream = src.extractfile("pob/src/Data/Skills/minion.lua")
    assert upstream, "Missing PoB2 pinned minion skill data"
    assert hashlib.sha256(upstream.read()).hexdigest() == minions["hashes"]["Data/Skills/minion.lua"]
    volc_upstream = src.extractfile("pob/src/Data/Skills/act_str.lua")
    assert volc_upstream, "Missing pinned PoB2 skill data for Volcano"
    volc_bytes = volc_upstream.read()
    assert hashlib.sha256(volc_bytes).hexdigest() == "038f31f8e3b7d2d8506d742900a4aa62391d48116c259bd154703efb5f18b1ee"
    volc = re.search(r'^skills\["VolcanoPlayer"\] = \{(.*?)^\}', volc_bytes.decode(), re.MULTILINE | re.DOTALL)
    assert volc, "Missing PoB2 VolcanoPlayer"
    lua_flags = re.findall(r'label = "([^"]+)".*?baseFlags = \{(.*?)\}', volc[1], re.DOTALL)
    assert [(label, "area = true" in flags) for label, flags in lua_flags] == [
        ("Eruption", True), ("Projectiles", True)
    ]
    volc_costs = re.findall(
        r'^\s*\[(\d+)\] = \{ critChance = 8, .*?cost = \{ Mana = (\d+), ManaPerMinute = (\d+), \}', volc[1], re.MULTILINE
    )
    assert len(volc_costs) == 40
    for level, mana, channel in volc_costs:
        assert archived_skills["VolcanoPlayer"]["per_level"][level]["costs"] == {
            "Mana": int(mana), "ManaPerMinute": int(channel)
        }
    print("Volcano visible Area flags and 40 level cost pairs independently match pinned PoB2")

bundle = root / "crates/calc/src"
# The raw action flag belongs to a stat set, not to the gem's Spell tag.
# Use the same stat-set key as the projected catalog (never the display name).
spell_dot_sets = sorted(
    (action_id, stat_set["label"][0] if stat_set.get("label") else stat_set["id"])
    for action_id, action in archived_skills.items()
    for stat_set in (action.get("stat_sets") or [])
    if any(
        stat.get("id") == "spell_damage_modifiers_apply_to_skill_dot" and stat.get("value", 1) == 1
        for stat in stat_set.get("static", {}).get("stats", [])
    )
)
assert len(spell_dot_sets) == len(set(spell_dot_sets))
print(f"{len(spell_dot_sets)} stat sets explicitly allow spell modifiers on damage over time")
energy_key = "generic_ongoing_trigger_1_maximum_energy_per_Xms_total_cast_time"
trigger_key = "generic_ongoing_trigger_triggers_at_maximum_energy"
energy_supports = {}
with tarfile.open(web / "skill-editor/pob-skill-sources.tar.gz", "r:gz") as src:
    sources = {}
    for ability_file, expected in {
        "act_str": "038f31f8e3b7d2d8506d742900a4aa62391d48116c259bd154703efb5f18b1ee",
        "act_dex": "dc44a042b5979f89d3c7fc791000324af0cbb4578d2c45d34e334b3f509559e1",
        "act_int": "3b56617bca91bb4b656bd8db25e9ed1bdd53cc8828cf2c8cfe214b06b0f5c666",
    }.items():
        member = src.extractfile(f"pob/src/Data/Skills/{ability_file}.lua")
        assert member
        lua = member.read()
        assert hashlib.sha256(lua).hexdigest() == expected
        sources[ability_file] = lua.decode()
    for action_id, info in archived_skills.items():
        # This is the child support exact ID, never a partial name.
        if not (info.get("support") or info.get("support_skill")) and not action_id.startswith("Support"):
            continue
        sets = info.get("stat_sets") or []
        if len(sets) != 1:
            continue
        flags = {s["id"]: s.get("value", 1) for s in sets[0]["static"].get("stats", []) if s and "id" in s}
        divisor = flags.get(energy_key)
        if not isinstance(divisor, int) or divisor <= 0:
            continue
        matcher = r'^skills\["' + re.escape(action_id) + r'"\] = \{(.*?)^\}'
        definitions = [m[1] for lua in sources.values() if (m := re.search(matcher, lua, re.MULTILINE | re.DOTALL))]
        if len(definitions) != 1:
            continue
        definition = definitions[0]
        units = re.findall(r'\{ "' + re.escape(energy_key) + r'", (\d+) \}', definition)
        assert units == [str(divisor)]
        automatic = flags.get(trigger_key) == 1
        assert (f'"{trigger_key}"' in definition) == automatic
        energy_supports[action_id] = {"msPerEnergy": divisor, "automaticAtThreshold": automatic}
assert len(energy_supports) >= 5
print(f"{len(energy_supports)} meta links with an exact base Energy divisor")
payloads = {
    "meta-energy-data.json": (json.dumps(energy_supports, sort_keys=True, separators=(",", ":")) + "\n").encode(),
    "spell-dot-sets.json": (json.dumps(spell_dot_sets, separators=(",", ":")) + "\n").encode(),
    "skill-damage-data.json": data,
    "minion-damage-data.json": (json.dumps(
        {key: minions[key] for key in ("schema", "source", "hashes", "rows")},
        ensure_ascii=False, separators=(",", ":")
    ) + "\n").encode(),
}
for name, payload in payloads.items():
    dest = bundle / name
    if args.check:
        assert dest.read_bytes() == payload, f"{name} differs from the pinned browser export"
    else:
        dest.write_bytes(payload)
print(f"{len(value['rows'])} pinned spell-hit references, source {digest}")
print(f"{len(minions['rows'])} pinned minion basic-action references, source {minions['source']}")
