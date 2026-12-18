"""Portable command proof pins the exact reviewed actor lists."""
import json
from pathlib import Path

import pytest
from export_minion_commands import ACTORS, actor_links


def test_reassigned_command_ownership_fails_closed(tmp_path: Path):
    actors = actor_links(ACTORS)
    assert "GasShotSkeletonSniperMinion" in actors["RaisedSkeletonSniper"]
    assert "ShatteringRoarSkeletalBruteMinion" in actors["RaisedSkeletonBrute"]
    changed = json.loads(ACTORS.read_bytes())
    changed["skill_lists"]["RaisedSkeletonBrute"] = ["GasShotSkeletonSniperMinion"]
    replacement = tmp_path / "altered-actor-proof.json"
    replacement.write_text(json.dumps(changed), encoding="utf-8")
    with pytest.raises(ValueError, match="Unexpected source SHA-256"):
        actor_links(replacement)
