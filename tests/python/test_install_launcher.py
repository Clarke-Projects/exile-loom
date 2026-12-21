"""Exercise the source installer's actual menu entry with Gio."""

import os
import shutil
import subprocess
import time
from pathlib import Path

import pytest

SCRIPT = Path(__file__).resolve().parents[2] / "tools/install.sh"


@pytest.fixture
def checkout(tmp_path: Path) -> tuple[Path, dict[str, str]]:
    root = tmp_path / "source with spaces"
    for folder in (
        "tools",
        "target/debug",
        "data/poe2-1.0.0.4-native-seed-v1",
        "data/layouts-73854d1d-v1",
        "assets",
        "bin",
    ):
        (root / folder).mkdir(parents=True)
    shutil.copyfile(SCRIPT, root / "tools" / SCRIPT.name)
    shutil.copyfile(SCRIPT.with_name("data-allowlist.txt"), root / "tools/data-allowlist.txt")
    stub = "#!/bin/sh\nexit 0\n"
    for name in (
        "bin/cargo",
        "bin/kbuildsycoca6",
        "bin/update-desktop-database",
        "target/debug/demon-planner-mcp",
    ):
        path = root / name
        path.write_text(stub)
        path.chmod(0o755)
    launcher = root / "target/debug/desktop"
    launcher.write_text(
        '#!/bin/sh\n[ "$1" = --verify-data ] && exit "${LOOM_VERIFY_STATUS:-0}"\nprintf "%s\\n" "$0" >"$LOOM_MARKER"\n'
    )
    launcher.chmod(0o755)
    env = os.environ | {
        "PATH": f"{root / 'bin'}:{os.environ['PATH']}",
        "XDG_DATA_HOME": str(root / "xdg"),
        "XDG_CACHE_HOME": str(root / "cache"),
        "LOOM_MARKER": str(root / "marker"),
    }
    return root, env


@pytest.mark.parametrize("prefix", ["install with spaces", 'café "$a" \\ literal %f'])
def test_generated_exec_launches_exact_install(
    checkout: tuple[Path, dict[str, str]], prefix: str,
) -> None:
    if shutil.which("gio") is None:
        pytest.skip("Gio CLI not installed")
    root, env = checkout
    subprocess.run(
        ["bash", root / "tools/install.sh", "--debug", "--no-fetch", "--prefix", prefix],
        env=env,
        check=True,
        timeout=15,
    )
    entry = root / "xdg/applications/io.github.demonmagus.Planner.desktop"
    subprocess.run(["gio", "launch", entry], cwd=root.parent, env=env, check=True, timeout=15)
    marker = Path(env["LOOM_MARKER"])
    for _ in range(100):
        if marker.is_file() and marker.stat().st_size:
            break
        time.sleep(0.02)
    assert marker.read_text().strip() == str(root / prefix / "target/debug/desktop")


def test_unrepresentable_prefix_does_not_replace_menu_entry(
    checkout: tuple[Path, dict[str, str]],
) -> None:
    root, env = checkout
    result = subprocess.run(
        ["bash", root / "tools/install.sh", "--debug", "--no-fetch", "--prefix", "invalid=prefix"],
        capture_output=True,
        text=True,
        env=env,
        check=False,
        timeout=15,
    )
    assert result.returncode == 2
    assert "--no-desktop" in result.stderr
    assert not (root / "xdg/applications").exists()


@pytest.mark.parametrize("failure", ["missing input", "failed copy", "invalid catalog"])
def test_failed_update_preserves_the_installed_data_and_binary(
    checkout: tuple[Path, dict[str, str]], failure: str,
) -> None:
    root, env = checkout
    prefix = root / "existing installation"
    (prefix / "data").mkdir(parents=True)
    (prefix / "data/retained.sqlite").write_bytes(b"working dataset")
    (prefix / "target/debug").mkdir(parents=True)
    (prefix / "target/debug/desktop").write_bytes(b"working app")
    if failure == "missing input":
        with (root / "tools/data-allowlist.txt").open("a") as entries:
            entries.write("missing-allowlisted-module\n")
    elif failure == "failed copy":
        copy = root / "bin/cp"
        copy.write_text("#!/bin/sh\nexit 1\n")
        copy.chmod(0o755)
    else:
        env["LOOM_VERIFY_STATUS"] = "1"

    result = subprocess.run(
        ["bash", root / "tools/install.sh", "--debug", "--no-fetch", "--prefix", prefix],
        env=env,
        capture_output=True,
        text=True,
        check=False,
        timeout=15,
    )
    assert result.returncode != 0
    assert (prefix / "data/retained.sqlite").read_bytes() == b"working dataset"
    assert (prefix / "target/debug/desktop").read_bytes() == b"working app"
    assert not list(prefix.glob("data.previous.*"))
    assert not (root / "xdg/applications").exists()


def test_successful_update_keeps_previous_catalog_outside_active_data(
    checkout: tuple[Path, dict[str, str]],
) -> None:
    root, env = checkout
    prefix = root / "existing installation"
    (prefix / "data").mkdir(parents=True)
    (prefix / "data/retained.sqlite").write_bytes(b"working dataset")
    (root / "data/.pre-private").mkdir()
    (root / "data/.pre-private/old.sqlite").write_bytes(b"local-only backup")
    subprocess.run(
        ["bash", root / "tools/install.sh", "--debug", "--no-fetch", "--no-desktop",
         "--prefix", prefix],
        env=env,
        check=True,
        timeout=15,
    )
    (previous,) = prefix.glob("data.previous.*")
    assert (previous / "retained.sqlite").read_bytes() == b"working dataset"
    assert sorted(p.name for p in (prefix / "data").iterdir()) == [
        "layouts-73854d1d-v1", "poe2-1.0.0.4-native-seed-v1",
    ]
    assert (root / "data/.pre-private/old.sqlite").read_bytes() == b"local-only backup"
