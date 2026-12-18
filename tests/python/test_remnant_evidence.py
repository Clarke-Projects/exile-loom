"""Regression checks for the exact remnant evidence and unsupported scenarios."""

import json
from pathlib import Path

import pytest
from export_remnant_evidence import PINNED_DATABASES, project

INDEX = Path(__file__).resolve().parents[2] / "docs/evidence/remnants-1.0.0.4.json"


def test_remnant_static_effects_keep_tags_actions_and_exact_rank_separate():
    with INDEX.open() as document:
        data = json.load(document)
    active = data["active"]["actions"]
    support = data["support"]["actions"]
    assert (len(active), len(support)) == (24, 12)
    assert sum(len(row["ranked_matching_stat_sets"]) for row in active) == 398
    assert data["active"]["source_database_sha256"] == PINNED_DATABASES["skill-gems.sqlite"]
    assert data["support"]["source_database_sha256"] == PINNED_DATABASES["support-gems.sqlite"]
    by_action = {row["action_id"]: row for row in active}
    assert by_action["LifeRemnantsPlayer"]["ranked_matching_stat_sets"]["20"][0]["lines"] == [
        "Each Remnant grants 410 Life",
    ]
    assert "RemnantCannotBeShared" in by_action["GrimFeastPlayer"]["types"]
    assert by_action["ExplosiveTransmutationPlayer"]["selection_evidence"] == ["remnant-tooltip"]
    assert sum(row["name"] == "Remnants of Kalguur" for row in active) == 2

    selfless = next(row for row in support if row["action_id"] == "SupportSelflessRemnantsPlayer")
    assert selfless["support_rules"]["allowed_types"] == ["GeneratesRemnants"]
    assert selfless["support_rules"]["excluded_types"] == ["RemnantCannotBeShared"]
    assert selfless["always"] == [
        "Remnants from Supported Skills affect Allies in your Presence instead of you when collected",
    ]


def test_remnant_export_refuses_unpinned_database_before_query(tmp_path):
    source = tmp_path / "skill-gems.sqlite"
    source.write_bytes(b"not the approved game database")
    with pytest.raises(ValueError, match="not the pinned RePoE input"):
        project(source)
