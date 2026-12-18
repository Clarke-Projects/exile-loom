"""Checked ascendancy grant evidence keys on exact asset and selected effect IDs."""

import json
from pathlib import Path

import pytest
from export_ascendancy_skill_grants import grant_art, pinned_db, project

ROOT = Path(__file__).resolve().parents[2]


def test_asset_identity_is_from_first_party_realm_and_exact_payload():
    url = (
        "https://web.poecdn.com/gen/image/"
        "WzIxLDE0LHsiayI6IjJEQXJ0L1NraWxsSWNvbnMvUmFuZ2VyQnJld0NvbmNvY3Rpb25GaXJlU2tpbGwiLCJyZWFsbSI6InBvZTIifV0"
        "/f1fc1c34e4/untrusted-filename.png"
    )
    assert grant_art(url) == "2DArt/SkillIcons/RangerBrewConcoctionFireSkill"
    assert grant_art(url.replace("web.poecdn.com", "example.com")) is None
    assert grant_art(url.replace("WzIx", "ZzIx")) is None


def test_grant_evidence_preserves_options_and_unresolved_rows():
    evidence = json.loads((ROOT / "docs/evidence/ascendancy-skill-grants-1.0.0.4.json").read_text())
    checked = evidence["checked_grants"]
    assert len(checked) == 65
    assert len(evidence["unresolved"]) == 26
    assert len({(row["node_id"], row["effect_id"]) for row in checked}) == len(checked)
    brew = {row["effect_id"]: row for row in checked if row["node_id"] == "57141"}
    assert set(brew) == {18940, 38004, 56618, 58379, 9710}
    assert brew[58379]["action_ids"] == ["AcidicConcoctionPlayer"]
    assert brew[58379]["gem_id"].endswith("SkillGemAscendancyPoisonousConcoction")
    assert all(row["effect_id"] is not None for row in checked if row["node_id"] == "11312")
    seed = ROOT / "data/poe2-1.0.0.4-native-seed-v1"
    archive = ROOT.parent / "My build/poe2-data/source_snapshot.tar.gz"
    if seed.is_dir() and archive.is_file():
        assert project(seed, archive) == evidence


def test_modified_sqlite_is_rejected_before_decode(tmp_path):
    counterfeit = tmp_path / "tree-graph.sqlite"
    counterfeit.write_bytes(b"not the pinned file")
    with pytest.raises(ValueError, match="source pin mismatch"):
        pinned_db(counterfeit)
