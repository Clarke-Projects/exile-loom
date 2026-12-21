"""Regression cases for installing runtime data in a disposable checkout."""

import hashlib
import shutil
import subprocess
from pathlib import Path

import pytest

SCRIPT = Path(__file__).resolve().parents[2] / "tools/fetch-data.sh"


@pytest.fixture
def checkout(tmp_path: Path) -> Path:
    root = tmp_path / "checkout with spaces"
    (root / "tools").mkdir(parents=True)
    (root / "data").mkdir()
    (root / "data" / "old.sqlite").write_bytes(b"previous")
    shutil.copyfile(SCRIPT, root / "tools" / SCRIPT.name)
    return root


def fetch(root: Path, payload: Path, *flags: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["bash", root / "tools" / SCRIPT.name, payload, *flags],
        capture_output=True,
        text=True,
        check=False,
        timeout=15,
    )


def seal(payload: Path) -> None:
    digest = hashlib.sha256(payload.read_bytes()).hexdigest()
    Path(f"{payload}.sha256").write_text(f"{digest}  {payload.name}\n")


@pytest.mark.parametrize("failure", ["missing-checksum", "wrong-checksum", "invalid-archive"])
def test_failed_forced_fetch_keeps_active_data(checkout: Path, failure: str) -> None:
    archive = checkout.parent / "payload.tar.zst"
    archive.write_bytes(b"not an archive")
    if failure == "wrong-checksum":
        Path(f"{archive}.sha256").write_text(f"{'0' * 64}\n")
    elif failure == "invalid-archive":
        seal(archive)

    result = fetch(checkout, archive, "--force")

    assert result.returncode != 0
    assert (checkout / "data" / "old.sqlite").read_bytes() == b"previous"
    assert not list(checkout.glob("data.prev-*"))
    assert not list(checkout.glob(".exile-loom-data.*"))


def test_verified_replacement_keeps_exact_previous_data(checkout: Path) -> None:
    payload = checkout.parent / "payload.tar.zst"
    source = checkout.parent / "payload"
    (source / "data").mkdir(parents=True)
    (source / "data" / "new.sqlite").write_bytes(b"replacement")
    subprocess.run(
        ["tar", "--zstd", "-cf", payload, "-C", source, "data"],
        check=True,
        timeout=10,
    )
    seal(payload)
    assert fetch(checkout, payload).returncode != 0
    assert (checkout / "data" / "old.sqlite").read_bytes() == b"previous"

    result = fetch(checkout, payload, "--force")

    assert result.returncode == 0, result.stderr
    assert (checkout / "data" / "new.sqlite").read_bytes() == b"replacement"
    (previous,) = checkout.glob("data.prev-*")
    assert (previous / "old.sqlite").read_bytes() == b"previous"
    assert not list(checkout.glob(".exile-loom-data.*"))


def test_exchange_failure_preserves_active_data(
    checkout: Path, monkeypatch: pytest.MonkeyPatch,
) -> None:
    payload = checkout.parent / "payload.tar.zst"
    source = checkout.parent / "payload"
    (source / "data").mkdir(parents=True)
    (source / "data" / "new.sqlite").write_bytes(b"replacement")
    subprocess.run(
        ["tar", "--zstd", "-cf", payload, "-C", source, "data"],
        check=True,
        timeout=10,
    )
    seal(payload)
    fake_bin = checkout.parent / "fake-bin"
    fake_bin.mkdir()
    fake_python = fake_bin / "python3"
    fake_python.write_text("#!/bin/sh\nexit 1\n")
    fake_python.chmod(0o755)
    monkeypatch.setenv("PATH", str(fake_bin), prepend=":")

    result = fetch(checkout, payload, "--force")

    assert result.returncode != 0
    assert "active data/ is unchanged" in result.stderr
    assert (checkout / "data" / "old.sqlite").read_bytes() == b"previous"
    assert not list(checkout.glob(".exile-loom-data.*"))
