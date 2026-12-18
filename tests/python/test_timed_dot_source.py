"""Reject plausible changes to reviewed timed-DoT contracts."""

import pytest
from verify_timed_dot import PINS, ROOT, verify

NATIVE = ROOT / "data/poe2-1.0.0.4-native-seed-v1"
POB = ROOT.parent / "My build/skill-editor/pob-skill-sources.tar.gz"
REPOE = ROOT.parent / "My build/poe2-data/source_snapshot.tar.gz"

@pytest.mark.skipif(
    not (NATIVE.is_dir() and POB.is_file() and REPOE.is_file()),
    reason="the independent raw data archives are present on the catalog checkout",
)
@pytest.mark.parametrize(("old", "new", "problem"), [
    ("duration_ms: 4000.", "duration_ms: 4500.", r"EssenceDrainPlayer: base duration"),
    ("application: Application::ProjectileHit,", "application: Application::ChosenEnemy,",
     r"EssenceDrainPlayer: changed application"),
    ('&["EssenceDrainPlayer", "ContagionPlayer"]', '&["EssenceDrainPlayer", "SoulrendPlayer"]',
     r"strongest-only scenario action inventory"),
    ('"ProlongedDurationSupportPlayerTwo",', '"ProlongedDurationSupportPlayer",',
     r"runtime duration support identity"),
])
def test_timed_dot_contract_drift_is_rejected(old: str, new: str, problem: str) -> None:
    text = PINS.read_text()
    assert old in text
    with pytest.raises(ValueError, match=problem):
        verify(NATIVE, POB, REPOE, text.replace(old, new, 1))
