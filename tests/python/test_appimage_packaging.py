"""Exercise the real AppImage packaging bootstrap without executing remote code."""

import hashlib
import os
import shutil
import subprocess
from pathlib import Path

import pytest

TOOLS = Path(__file__).resolve().parents[2] / "tools"


def executable(path: Path, contents: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(contents)
    path.chmod(0o755)


@pytest.fixture
def packaging(tmp_path: Path) -> tuple[Path, Path, dict[str, str]]:
    root = tmp_path / "checkout with spaces"
    prefix = root / "prefix"
    cache = root / "tool cache"
    for folder in ("tools", "payloads", "bin", "assets/branding", "prefix/assets",
                   "prefix/data/poe2-1.0.0.4-native-seed-v1",
                   "prefix/data/layouts-73854d1d-v1", "prefix/target/release", "tool cache"):
        (root / folder).mkdir(parents=True)
    for name in ("make-appimage.sh", "data-allowlist.txt"):
        shutil.copyfile(TOOLS / name, root / "tools" / name)
    executable(root / "tools/ensure-fresh-install.sh", "#!/bin/sh\nexit 0\n")
    for name in ("desktop", "demon-planner-mcp"):
        executable(prefix / "target/release" / name, "#!/bin/sh\nexit 0\n")
    (root / "assets/branding/planner.svg").write_text("<svg/>")
    payload = '''#!/bin/sh
set -eu
[ "$1" = --appimage-extract ]
printf '%s\\n' "$0" >> "$LOOM_EXECUTED"
mkdir -p squashfs-root
cat > squashfs-root/AppRun <<'EOF'
#!/bin/sh
if [ "$1" = --appdir ]; then
  mkdir -p "$2/usr/lib"
else
  printf 'fixture AppImage\\n' > "$2"
  if [ "${LOOM_FAIL_PACK:-0}" = 1 ]; then exit 78; fi
fi
EOF
chmod +x squashfs-root/AppRun
'''
    pins = []
    for name in ("linuxdeploy.AppImage", "appimagetool.AppImage"):
        path = root / "payloads" / name
        executable(path, payload)
        pins.append(f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {name}\n")
    (root / "tools/appimage-tools.sha256").write_text("".join(pins))
    executable(root / "bin/curl", '''#!/bin/sh
set -eu
[ "$1 $2 $3" = '-sL --fail -o' ]
case "$5" in
  *linuxdeploy*) source=linuxdeploy.AppImage ;;
  *appimagetool*) source=appimagetool.AppImage ;;
  *) exit 2 ;;
esac
cp "$LOOM_PAYLOADS/$source" "$4"
''')
    env = os.environ | {
        "PATH": f"{root / 'bin'}:{os.environ['PATH']}",
        "APPIMAGE_TOOLS": str(cache),
        "LOOM_PAYLOADS": str(root / "payloads"),
        "LOOM_EXECUTED": str(root / "executed"),
    }
    return root, cache, env


def run_packaging(root: Path, env: dict[str, str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["bash", root / "tools/make-appimage.sh", root / "prefix", root / "output.AppImage"],
        env=env, capture_output=True, text=True, timeout=15, check=False,
    )


@pytest.mark.parametrize("cached", [False, True])
def test_verified_tools_are_freshly_extracted(packaging, cached):
    root, cache, env = packaging
    if cached:
        for path in (root / "payloads").iterdir():
            shutil.copyfile(path, cache / path.name)
    for name in ("linuxdeploy-sq", "appimagetool-sq"):
        # Old, tampered extraction must not be used, even with valid image pins.
        executable(cache / name / "AppRun", "#!/bin/sh\nexit 89\n")
    result = run_packaging(root, env)
    assert result.returncode == 0, result.stderr
    assert (root / "output.AppImage").read_text() == "fixture AppImage\n"
    assert (root / "executed").read_text().splitlines() == [
        str(cache / "linuxdeploy.AppImage"), str(cache / "appimagetool.AppImage"),
    ]
    assert not list((root / "dist").glob(".appimage-work.*"))


@pytest.mark.parametrize("kind", ["fresh mismatch", "cached mismatch", "missing pin", "duplicate pin"])
def test_invalid_tool_is_never_executed(packaging, kind):
    root, cache, env = packaging
    name = "linuxdeploy.AppImage"
    if kind == "fresh mismatch":
        executable(root / "payloads" / name, "#!/bin/sh\nexit 99\n")
    elif kind == "cached mismatch":
        executable(cache / name, "#!/bin/sh\nexit 99\n")
    else:
        pins = root / "tools/appimage-tools.sha256"
        lines = pins.read_text().splitlines(keepends=True)
        pins.write_text("".join(lines[1:] if kind == "missing pin" else lines + lines[:1]))
    result = run_packaging(root, env)
    assert result.returncode != 0
    assert "Checksum mismatch" in result.stderr or "checksum pin" in result.stderr
    assert not (root / "executed").exists()
    assert not (root / "output.AppImage").exists()
    if kind == "fresh mismatch":
        assert not (cache / name).exists()


def test_failed_packing_does_not_replace_previous_appimage(packaging):
    root, _, env = packaging
    out = root / "output.AppImage"
    out.write_bytes(b"previous good AppImage")
    env["LOOM_FAIL_PACK"] = "1"
    result = run_packaging(root, env)
    assert result.returncode != 0
    assert out.read_bytes() == b"previous good AppImage"
    assert not list(root.glob(".appimage-output.*"))
