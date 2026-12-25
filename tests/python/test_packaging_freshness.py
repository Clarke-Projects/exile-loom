"""Regression tests for the shared native package staging entry point."""

import os
import shutil
import subprocess
from pathlib import Path

import pytest

TOOLS = Path(__file__).resolve().parents[2] / "tools"


@pytest.mark.parametrize("changed", [None, "mcp", "manifest", "artwork", "data", "missing layout"])
def test_refresh_considers_both_binaries_and_runtime_sources(tmp_path: Path, changed: str | None):
    root = tmp_path / "checkout"
    prefix = root / "package prefix"
    for folder in ("crates", ".cargo", "assets", "tools", "data/seed", "data/layouts",
                   "package prefix/assets", "package prefix/data/seed", "package prefix/data/layouts",
                   "package prefix/target/release"):
        (root / folder).mkdir(parents=True)
    files = ("Cargo.toml", "Cargo.lock", "crates/skill.rs", ".cargo/config.toml", "assets/icon.svg",
             "data/seed/catalog.sqlite", "data/layouts/tree.json")
    for name in files:
        (root / name).write_text("source")
    shutil.copyfile(TOOLS / "ensure-fresh-install.sh", root / "tools/ensure-fresh-install.sh")
    (root / "tools/data-allowlist.txt").write_text("seed\nlayouts\n")
    installer = root / "tools/install.sh"
    installer.write_text('#!/bin/sh\nprintf "%s\\n" "$@" > "$LOOM_MARKER"\n')
    installer.chmod(0o755)
    desktop = prefix / "target/release/desktop"
    mcp = prefix / "target/release/demon-planner-mcp"
    for path in (desktop, mcp):
        path.write_text("binary")
        path.chmod(0o755)
    for path in (root / name for name in (*files, "tools/install.sh", "tools/data-allowlist.txt")):
        os.utime(path, (100, 100))
    for path in (desktop, mcp):
        os.utime(path, (200, 200))
    if changed == "mcp":
        os.utime(mcp, (50, 50))
    elif changed == "manifest":
        os.utime(root / "Cargo.toml", (300, 300))
    elif changed == "artwork":
        os.utime(root / "assets/icon.svg", (300, 300))
    elif changed == "data":
        os.utime(root / "data/seed/catalog.sqlite", (300, 300))
    elif changed == "missing layout":
        (prefix / "data/layouts").rmdir()
    marker = root / "installed"
    subprocess.run(["bash", root / "tools/ensure-fresh-install.sh", prefix],
                   env=os.environ | {"LOOM_MARKER": str(marker)}, check=True, timeout=15)
    if changed is None:
        assert not marker.exists()
    else:
        assert marker.read_text().splitlines() == ["--prefix", str(prefix), "--no-desktop"]
