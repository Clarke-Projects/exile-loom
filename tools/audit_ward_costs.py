#!/usr/bin/env python3
"""Replay exact Ward cost ownership and rank rows without executing Lua."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sqlite3
import tarfile
from pathlib import Path
from typing import Any

REPOE_SHA = "616b271b223f45ed14e3d41eb4c1ca653245f7c1d70af69cc4b2ffa30722c959"
POB_SHA = "8a175cc042a8a2debf405935ad06ad1e70326360dfef91844b000bc58be672d8"
RANK_GOLDENS = {
    "HollowShellPlayer": {"Ward": 13},
    "RainOfBladesPlayer": {"Ward": 59},
    "RainOfBladesTriggeredPlayer": {"Ward": 27},
    "RunicReprievePlayer": {"WardPerMinute": 780},
    "SkyfallPlayer": {"Ward": 135},
    "WardboundMinionsPlayer": {"Ward": 59},
}
SEMANTICS = {
    "MetaAnimusSplintersPlayer": ("base_skill_ward_cost_as_%_of_life_and_mana_cost", 100),
    "SupportOlrothsConvictionPlayer": ("base_ward_cost_+", 500),
    "SupportRunicExtractionPlayer": ("base_skill_ward_cost_as_%_of_life_and_mana_cost", 20),
    "SupportScouringFlamePlayer": ("base_skill_ward_cost_as_%_of_life_and_mana_cost", 25),
    "SupportRunicInfusionPlayer": ("base_ward_cost_+_%_of_maximum_ward", 20),
    "SupportOlrothsHubrisPlayer": ("base_ward_cost_+_%_of_maximum_ward", 20),
    "SupportFistOfKalguurPlayer": ("support_slam_spend_%_supported_skill_cost_as_ward_for_runic_boost", 150),
    "SupportHealingRunesPlayer": ("support_healing_runes_maximum_ward_spent_per_pulse_%", 10),
    "RunicReprievePlayer": ("rune_ward_requires_%_maximum_ward_to_perform", 20),
    "EternalMarchPlayer": ("skill_eternal_march_maximum_ward_cost", None),
    "LeylinesPlayer": ("skill_leylines_ward_degeneration_per_minute", None),
}
# The PoB v0.26 archive has the *support's* row but not its triggered child.
POB_MISSING_ACTIONS = {"ConcussiveRunesPlayer"}
SKILL_BLOCK = re.compile(r'^skills\["([^"]+)"\] = \{(.*?)(?=^skills\["|\Z)', re.MULTILINE | re.DOTALL)
LEVEL_COST = re.compile(r'^\s*\[(\d+)\] = .*?\bcost = \{([^}]+)\}', re.MULTILINE)
WARD_NUMBER = re.compile(r"\b(Ward(?:PerMinute|Percent)?)\s*=\s*(\d+)\s*,")


def digest(path: Path) -> str:
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def read_tar(archive: tarfile.TarFile, name: str) -> str:
    stream = archive.extractfile(name)
    if stream is None:
        raise ValueError(f"Missing pinned file {name}")
    with stream:
        return stream.read().decode()


def ward(payload: dict[str, Any]) -> dict[str, int]:
    return {key: value for key, value in payload.get("costs", {}).items() if key.startswith("Ward")}


def check(catalog: Path, repoe: Path, pob: Path) -> dict[str, Any]:
    assert digest(repoe) == REPOE_SHA and digest(pob) == POB_SHA, "Source archive SHA mismatch"
    with tarfile.open(repoe) as archive:
        gems = json.loads(read_tar(archive, "rep-skill_gems.min.json"))
        skills = json.loads(read_tar(archive, "rep-skills.min.json"))
    with tarfile.open(pob) as archive:
        pob_costs = {
            action: {
                rank: {unit: int(value) for unit, value in WARD_NUMBER.findall(cost)}
                for rank, cost in LEVEL_COST.findall(block)
            }
            for member in archive
            if member.isfile()
            for action, block in SKILL_BLOCK.findall(read_tar(archive, member.name))
        }
    manifest = json.loads((catalog / "manifest.json").read_text())
    assert manifest["id"] == "poe2-1.0.0.4-native-seed-v1", "Unexpected catalog revision"
    inventory: list[dict[str, Any]] = []
    observed_golden = {}
    missing_actions = set()
    for module in ("skill", "support"):
        db = catalog / f"{module}-gems.sqlite"
        assert digest(db) == manifest["files"][db.name], f"Catalog SHA mismatch for {db.name}"
        with sqlite3.connect(f"{db.resolve().as_uri()}?immutable=1", uri=True) as conn:
            for id_, name, raw in conn.execute(
                "SELECT id, name, detail_json FROM entries WHERE instr(detail_json,'Ward') > 0 ORDER BY id"
            ):
                detail = json.loads(raw)
                for effect in detail.get("effects", []):
                    static = ward(effect.get("static", {}))
                    ranks = {rank: cost for rank, row in effect.get("levels", {}).items() if (cost := ward(row))}
                    if not static and not ranks:
                        continue
                    action = effect["id"]
                    source = skills[action]
                    assert detail["state"] == "released" and action in gems[id_]["grants_skills"]
                    assert static == ward(source.get("static", {}))
                    source_ranks = {
                        rank: cost for rank, row in source.get("per_level", {}).items() if (cost := ward(row))
                    }
                    assert ranks == source_ranks
                    ranks_checked = 0
                    if ranks:
                        assert set(ranks) == {str(rank) for rank in range(1, 41)}
                        if action in pob_costs:
                            assert all(pob_costs[action].get(rank) == cost for rank, cost in ranks.items()), action
                            ranks_checked = len(ranks)
                        else:
                            missing_actions.add(action)
                    elif action in pob_costs:
                        proof = [cost for cost in pob_costs[action].values() if cost]
                        assert proof and all(cost == static for cost in proof), action
                    if action in RANK_GOLDENS:
                        observed_golden[action] = ranks["20"]
                    inventory.append({
                        "module": module, "gem_id": id_, "gem": name, "action_id": action,
                        "action_name": effect["name"], "rank_rows": len(ranks),
                        "pob_rank_rows_verified": ranks_checked,
                        "rank_20": ranks.get("20"), "static_base_only": static,
                    })
    # Positive/negative identities used to distinguish an evidenced link
    # from a merely similar display name or a paid child of the wrong owner.
    for gem_id, action, required, prohibited, cost in (
        ("Metadata/Items/Gems/SkillGemTriskelionCascade", "TriskelionCascadePlayer",
         "EmpowersOtherSkill", "IndeterminateEmpowermentAmount", {"Ward": 155}),
        ("Metadata/Items/Gem/SkillGemAncestralCry", "AncestralCryPlayer",
         "EmpowersOtherSkill", "IndeterminateEmpowermentAmount", {"Mana": 44}),
        ("Metadata/Items/Gem/SkillGemFireball", "FireballPlayer",
         "Hit", "Triggered", {"Mana": 104}),
    ):
        assert action in gems[gem_id]["grants_skills"]
        fixture = skills[action]
        flags = fixture["active_skill"]["types"]
        assert required in flags and prohibited not in flags
        assert fixture["per_level"]["20"]["costs"] == cost
    assert "IndeterminateEmpowermentAmount" in skills["RainOfBladesPlayer"]["active_skill"]["types"]
    assert "EmpowersOtherSkill" not in skills["EntanglePlayer"]["active_skill"]["types"]
    assert observed_golden == RANK_GOLDENS
    assert missing_actions == POB_MISSING_ACTIONS
    assert sum(entry["rank_rows"] for entry in inventory) == 960
    assert sum(entry["pob_rank_rows_verified"] for entry in inventory) == 920
    assert sum(bool(entry["static_base_only"]) for entry in inventory) == 4
    for action, (stat_id, value) in SEMANTICS.items():
        stats = [
            stat for stat_set in skills[action]["stat_sets"]
            for stat in stat_set["static"].get("stats", [])
            if stat["id"] == stat_id
        ]
        assert len(stats) == 1 and stats[0].get("value") == value, action
    return {
        "dataset": manifest["id"], "source_archives": {"repoe_sha256": REPOE_SHA, "pob_sha256": POB_SHA},
        "base_cost_inventory": inventory,
        "distinct_dynamic_stat_evidence_not_applied": SEMANTICS,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--catalog", type=Path, required=True)
    parser.add_argument("--repoe-archive", type=Path, required=True)
    parser.add_argument("--pob-archive", type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(check(args.catalog, args.repoe_archive, args.pob_archive), indent=2))


if __name__ == "__main__":
    main()
