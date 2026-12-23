"""A native regression cannot silently fall out of all display-test harnesses."""

from pathlib import Path

import pytest
from check_native_qa_registry import ROOT, check


def test_native_registry_has_no_unassigned_tests():
    assert "explicit special harnesses" in check(ROOT)


def test_native_registry_reports_missing_and_stale_tests(tmp_path: Path):
    sources = tmp_path / "crates/desktop/src"
    sources.mkdir(parents=True)
    (sources / "module.rs").write_text(
        '#[ignore = "display"]\nfn native_a() {}\n#[ignore]\nfn native_ab() {}'
    )
    tools = tmp_path / "tools"
    qa = tools / "qa"
    qa.mkdir(parents=True)
    (tools / "native_qa.sh").write_text("run native_a")
    (tools / "wayland_qa.sh").write_text("")
    (qa / "wayland_extended_cases.txt").write_text("")
    (qa / "wayland_special_cases.txt").write_text("")
    with pytest.raises(ValueError, match="unassigned=.*native_ab"):
        check(tmp_path)
    (qa / "wayland_extended_cases.txt").write_text("native_ab\n")
    # An X11-only reference must not meet mandatory Wayland coverage.
    with pytest.raises(ValueError, match="unassigned=.*native_a"):
        check(tmp_path)
    (qa / "wayland_extended_cases.txt").write_text("native_a\nnative_ab\n")
    assert "2 ignored desktop tests assigned" in check(tmp_path)
    (qa / "wayland_special_cases.txt").write_text("not_real # stale\n")
    with pytest.raises(ValueError, match="stale=.*not_real"):
        check(tmp_path)


def test_registry_compiler_listing_detects_parser_disagreement(tmp_path: Path):
    listing = tmp_path / "compiled.txt"
    listing.write_text("test_module::not_present: test\n")
    with pytest.raises(ValueError, match="Compiler/source ignored test mismatch"):
        check(ROOT, listing)
