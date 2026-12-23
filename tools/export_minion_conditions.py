#!/usr/bin/env python3
"""Extract exact actor/action joins and intrinsic condition evidence from PoB2 v0.26.0."""

import argparse
import hashlib
import json
import re
import tarfile
from pathlib import Path

PINS = {
    "Minions.lua": "e7179200509d57cc16bcea700ac8ded80514daff740293ef079d901045ab74d3",
    "act_int.lua": "3b56617bca91bb4b656bd8db25e9ed1bdd53cc8828cf2c8cfe214b06b0f5c666",
    "act_dex.lua": "dc44a042b5979f89d3c7fc791000324af0cbb4578d2c45d34e334b3f509559e1",
    "act_str.lua": "038f31f8e3b7d2d8506d742900a4aa62391d48116c259bd154703efb5f18b1ee",
    "other.lua": "7df28949cdf4112ee7bcb9089d80b242e2d122007c1eb571ba799806a82ad6a6",
    "minion.lua": "cb506cc85bb26364f7d44bec522ace7dfe2e82d1bdb02340fd8468dffbf61ccd",
    "spectre.lua": "1fe29d11a5339c4a1ee13289794fe04fcf0ac078697efd7672b356f48498dbb3",
}
REVIEWED = {
    "active_skill_hit_damage_freeze_multiplier_+%_final": "{}% more Freeze Buildup",
    "hit_damage_freeze_multiplier_+%": "{}% increased Freeze Buildup",
    "active_skill_hit_damage_stun_multiplier_+%_final": "{}% more Stun Buildup",
    "active_skill_shock_chance_+%_final": "{}% more Chance to Shock",
    "active_skill_ignite_chance_+%_final": "{}% more Chance to Ignite",
    "active_skill_ignite_effect_+%_final": "{}% more Ignite Magnitude",
    "base_chance_to_poison_on_hit_%": "{}% Chance to Poison on Hit",
    "base_chance_to_inflict_bleeding_%": "{}% Chance to Inflict Bleeding",
    "base_poison_duration_+%": "{}% increased Poison Duration",
}
CONDITION = re.compile(
    r"\b(?:freez\w*|frozen|chill\w*|stun\w*|poison\w*|bleed\w*|ignite\w*|"
    r"shock(?:ed|ing|s)?|electrocut\w*|pin(?:ned|ning)?|daze\w*|"
    r"armour break\w*|break\w* armour|flammability|drench\w*|intimidat\w*|"
    r"wither\w*|blind\w*|maim\w*|exposure)\b",
    re.IGNORECASE,
)
OUT = Path(__file__).resolve().parents[1] / "crates/calc/src/minion-condition-actions.json"


def blocks(src: str, table: str) -> dict[str, str]:
    pairs = re.findall(rf'^{table}\["([^"]+)"\] = \{{(.*?)^\}}', src, re.MULTILINE | re.DOTALL)
    # Two conflicting Spectre definitions are intentionally omitted by the
    # existing v0.26.0 catalog too. Never choose between duplicate bodies.
    conflicts = {key for key, _ in pairs if sum(name == key for name, _ in pairs) > 1}
    if conflicts - {"MASKelpDregCrossbow", "MPWKelpDregPuncture"}:
        raise ValueError(f"Unreviewed duplicate {table} definitions: {conflicts}")
    return {key: body for key, body in pairs if key not in conflicts}


def names(body: str, key: str) -> list[str]:
    match = re.search(rf"^\s*{key} = \{{([^}}]*)\}}", body, re.MULTILINE)
    return re.findall(r'"([^"]+)"', match[1]) if match else []


def field(body: str, key: str) -> str:
    match = re.search(rf'^\s*{key} = "([^"\n]+)",', body, re.MULTILINE)
    return match[1] if match else ""


def project(actor_path: Path, archive: Path) -> dict:
    raw = {"Minions.lua": actor_path.read_bytes()}
    with tarfile.open(archive) as source:
        for name in PINS:
            if name == "Minions.lua":
                continue
            member = source.extractfile(f"pob/src/Data/Skills/{name}")
            if member is None:
                raise ValueError(f"Missing {name}")
            with member:
                raw[name] = member.read()
    for key, expected in PINS.items():
        if hashlib.sha256(raw[key]).hexdigest() != expected:
            raise ValueError(f"Wrong source SHA-256: {key}")
    src = {key: data.decode() for key, data in raw.items()}
    actors = blocks(src["Minions.lua"], "minions")
    owner_actions = {key: names(body, "skillList") for key, body in actors.items()}
    grants = {}
    for filename in ("act_int.lua", "act_dex.lua", "act_str.lua", "other.lua"):
        for action, body in blocks(src[filename], "skills").items():
            owned = [actor for actor in names(body, "minionList") if actor in owner_actions]
            if owned:
                grants[action] = owned
    actions = {}
    for filename in ("minion.lua", "spectre.lua"):
        for action, body in blocks(src[filename], "skills").items():
            description = field(body, "description")
            components = []
            for statset in re.findall(r'^\t\t\[\d+\] = \{\n(.*?)^\t\t\},$', body, re.MULTILINE | re.DOTALL):
                label = field(statset, "label")
                if not label:
                    continue
                const = re.search(r'constantStats = \{\n(.*?)^\t\t\t\},', statset, re.MULTILINE | re.DOTALL)
                lines = {}
                if const:
                    for key, value in re.findall(r'\{ "([^"]+)", (-?\d+) \}', const[1]):
                        if key in REVIEWED:
                            lines[key] = REVIEWED[key].format(value)
                if lines:
                    components.append({"label": label, "stats": lines})
            if components or CONDITION.search(description):
                if action in actions:
                    raise ValueError(f"Action conflict: {action}")
                actions[action] = {
                    "name": field(body, "name"),
                    "file": filename,
                    "description": description if CONDITION.search(description) else None,
                    "components": components,
                }
    return {"schema": 1, "sha256": PINS, "grants": grants,
            "actor_actions": owner_actions, "actions": actions}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("actor_source", type=Path)
    parser.add_argument("skill_archive", type=Path)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    payload = json.dumps(project(args.actor_source, args.skill_archive), sort_keys=True, indent=2) + "\n"
    if args.check:
        if OUT.read_text() != payload:
            raise ValueError("Pinned condition-action export is stale")
    else:
        OUT.write_text(payload)


if __name__ == "__main__":
    main()
