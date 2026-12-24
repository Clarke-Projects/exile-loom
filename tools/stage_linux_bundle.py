#!/usr/bin/env python3
"""Stage a private, reproducible Linux bundle. No installation or network."""
import argparse
import gzip
import hashlib
import json
import os
import re
import shutil
import sqlite3
import subprocess
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
APP_ID = "io.github.demonmagus.Planner"
BUNDLE = "demon-magus-linux"
DATASET = "poe2-1.0.0.4-native-seed-v1"
CATALOG_SHA = "9f06d1ece1ec7e3b9b52d8dc8ea756caa0054a656259759fa9039288d6302d72"
TREE_SHA = "765bcfa6f95d7361d8f0dbd820a38b32fe0a02ecf616bfbac75eba4b8e0f5966"
COUNTS = {
    "base-items.sqlite": {"entries": 3474},
    "uniques.sqlite": {"entries": 517},
    "prefixes.sqlite": {"entries": 3074},
    "suffixes.sqlite": {"entries": 2820},
    "special-mods.sqlite": {"entries": 12803},
    "skill-gems.sqlite": {"entries": 644},
    "support-gems.sqlite": {"entries": 708},
    "augments.sqlite": {"entries": 318},
    "reference.sqlite": {"entries": 356},
    "item-pools.sqlite": {"base_pool": 2114, "pool_mods": 102627},
    "tree-graph.sqlite": {"nodes": 5593, "groups": 2046, "class_index": 12},
}
LAUNCHER = '''#!/bin/sh
set -eu
launcher=$(readlink -f -- "$0")
prefix=$(dirname -- "$(dirname -- "$launcher")")
export DEMON_DATA_DIR="$prefix/share/demon-magus/data/@DATASET@"
export DEMON_ASSET_DIR="$prefix/share/demon-magus/assets/preview"
export DEMON_ICON_DIR="$prefix/share/icons"
export DEMON_CATALOG_ART_DIR="$prefix/share/demon-magus/assets/catalog-art"
unset DEMON_SOURCE_REVISION
if [ -r "$prefix/SOURCE-COMMIT" ]; then
    read -r DEMON_SOURCE_REVISION < "$prefix/SOURCE-COMMIT"
    export DEMON_SOURCE_REVISION
fi
exec "$prefix/libexec/demon-magus" "$@"
'''.replace("@DATASET@", DATASET)
MCP_LAUNCHER = """#!/bin/sh
set -eu
launcher=$(readlink -f -- "$0")
prefix=$(dirname -- "$(dirname -- "$launcher")")
if [ "$#" -eq 1 ] && [ "$1" = "--without-catalog" ]; then
    exec "$prefix/libexec/demon-planner-mcp"
fi
if [ "$#" -ne 0 ]; then
    printf '%s\\n' 'Usage: demon-planner-mcp [--without-catalog]' >&2
    exit 2
fi
exec "$prefix/libexec/demon-planner-mcp" --release "$prefix/share/demon-magus/data/@DATASET@"
""".replace("@DATASET@", DATASET)
DESKTOP = f"""[Desktop Entry]
Type=Application
Name=Exile Loom
GenericName=Path of Exile 2 Build Planner
Comment=Plan builds, inspect gear and manage loot filters offline
Exec=exile-loom
Icon={APP_ID}
Terminal=false
Categories=Game;
StartupNotify=true
"""
ICON = ROOT / "assets/branding/planner.svg"
NOTES = """Exile Loom local Linux QA bundle
=================================
Run bin/exile-loom, not libexec/demon-magus directly. The previous
bin/demon-magus launcher remains a compatibility alias.
If bundled, bin/demon-planner-mcp is a separate read-only stdio endpoint.
It opens the bundled catalog only and does not register with any MCP client.
The desktop-entry template expects the launcher on PATH and its matching
icon in an icon search directory. Staging does not register either file.
Needs compatible Linux system libraries including GTK 4.10 or later,
libwebp (pulled in directly, not a GTK image plugin), and SQLite. A private staging artifact for the existing project; no redistribution
or licensing clearance is claimed. Contains project build/assets; do not share
without reviewing the contents and the underlying game artwork rights.
"""


def original_file(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"expected regular file: {path}")
    return path


def checksum(path):
    with original_file(path).open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def verify_release(path):
    if path.is_symlink() or not path.is_dir():
        raise ValueError("the catalog release is not a regular directory")
    manifest = json.loads(original_file(path / "manifest.json").read_text(encoding="utf-8"))
    if (
        manifest.get("schema") != 1
        or manifest.get("id") != DATASET
        or manifest.get("catalog_sha256") != CATALOG_SHA
        or manifest.get("tree_content_sha256") != TREE_SHA
        or set(manifest.get("files", {})) != set(COUNTS)
    ):
        raise ValueError("catalog manifest does not match the pinned modular release")
    for filename, rows in COUNTS.items():
        p = original_file(path / filename)
        if checksum(p) != manifest["files"][filename]:
            raise ValueError(f"catalog checksum mismatch: {filename}")
        db = sqlite3.connect(p.resolve().as_uri() + "?mode=ro&immutable=1", uri=True)
        try:
            if db.execute("PRAGMA quick_check").fetchall() != [("ok",)]:
                raise ValueError(f"catalog SQLite integrity check failed: {filename}")
            for table, count in rows.items():
                actual, = db.execute(f'SELECT count(*) FROM "{table}"').fetchone()
                if actual != count:
                    raise ValueError(f"unexpected catalog rows: {filename}/{table}: {actual}")
        finally:
            db.close()


def write(path, content, mode=0o644):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(content, encoding="utf-8", newline="\n")
    path.chmod(mode)


def copy(source, destination, mode=0o644):
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(original_file(source), destination)
    destination.chmod(mode)


def elf_architecture(binary):
    with original_file(binary).open("rb") as f:
        head = f.read(20)
    if len(head) < 20 or head[:4] != b"\x7fELF" or head[4] != 2 or head[5] != 1:
        raise ValueError("expected a 64-bit little-endian Linux desktop ELF")
    machine = int.from_bytes(head[18:20], "little")
    if machine not in {62, 183}:
        raise ValueError(f"unsupported Linux ELF machine {machine}")
    return {62: "x86_64", 183: "aarch64"}[machine]


LAYOUT_CLASSES = ["marauder", "witch", "ranger", "duelist", "shadow", "templar", "warrior", "sorceress", "huntress", "mercenary", "monk", "druid"]
LAYOUT_LAYERS = ["attributes", "small", "notables", "keystones", "special"]

def copy_layouts(source, target):
    """The promotion command first runs the semantic verifier against the tree."""
    expected = {f"classes/{name}.sqlite" for name in LAYOUT_CLASSES} | {
        f"passives/{layer}.sqlite" for layer in LAYOUT_LAYERS
    }
    manifest = json.loads(original_file(source / "manifest.json").read_text(encoding="utf-8"))
    if source.is_symlink() or (
        manifest.get("schema") != 1
        or manifest.get("catalog") != DATASET
        or manifest.get("tree_source_sha256") != TREE_SHA
        or set(manifest.get("files", {})) != expected
    ):
        raise ValueError("unverified class/passive layout source")
    for key in sorted(expected):
        if checksum(source / key) != manifest["files"][key]:
            raise ValueError(f"layout database digest mismatch: {key}")
        copy(source / key, target / key)
    copy(source / "manifest.json", target / "manifest.json")

def stage(binary, release, images, bundle, mcp_binary=None, layouts=None, source_revision=None):
    arch = elf_architecture(binary)
    verify_release(release)
    copy(binary, bundle / "libexec/demon-magus", 0o755)
    write(bundle / "bin/exile-loom", LAUNCHER, 0o755)
    write(bundle / "bin/demon-magus", '#!/bin/sh\nexec "$(dirname -- "$(readlink -f -- "$0")")/exile-loom" "$@"\n', 0o755)
    if mcp_binary is not None:
        if elf_architecture(mcp_binary) != arch:
            raise ValueError("desktop and MCP binaries must target the same Linux architecture")
        copy(mcp_binary, bundle / "libexec/demon-planner-mcp", 0o755)
        write(bundle / "bin/demon-planner-mcp", MCP_LAUNCHER, 0o755)
    write(bundle / f"share/applications/{APP_ID}.desktop", DESKTOP)
    copy(ICON, bundle / f"share/icons/hicolor/scalable/apps/{APP_ID}.svg")
    write(bundle / "LOCAL-QA.txt", NOTES)
    share = bundle / "share/demon-magus"
    for filename in ["manifest.json", *sorted(COUNTS)]:
        copy(release / filename, share / "data" / DATASET / filename)
    verify_release(share / "data" / DATASET)
    if images.is_symlink() or not images.is_dir():
        raise ValueError("preview artwork source must be a regular directory")
    if not ((images / "banner.png").is_file() and any(images.glob("gear-*.webp")) and any(images.glob("gem-*.webp"))):
        raise ValueError("missing runtime banner, gear or gem artwork")
    for p in sorted(images.iterdir()):
        if not re.fullmatch(r"[a-z0-9][a-z0-9.-]*\.(png|webp)", p.name):
            continue
        with original_file(p).open("rb") as f:
            header = f.read(12)
        if (p.suffix == ".png" and not header.startswith(b"\x89PNG\r\n\x1a\n")) or (
            p.suffix == ".webp" and not (header.startswith(b"RIFF") and header[8:12] == b"WEBP")
        ):
            raise ValueError(f"unexpected image type: {p.name}")
        copy(p, share / "assets/preview" / p.name)
    catalogue = images.parent / "catalog-art"
    if (catalogue / "manifest.json").is_file():
        art_manifest = json.loads(original_file(catalogue / "manifest.json").read_text())
        if art_manifest.get("schema") != 1:
            raise ValueError("unrecognized catalog art manifest")
        for relative, meta in art_manifest["verified_bindings"].items():
            if not re.fullmatch(r"poe2-(?:gear|gems|codex)/[a-f0-9]{19,20}\.webp",relative):
                raise ValueError(f"unverified art path: {relative}")
            src = catalogue / relative
            if checksum(src) != meta["sha256"]:
                raise ValueError(f"staged art has changed: {relative}")
            copy(src, share / "assets/catalog-art" / relative)
        copy(catalogue / "manifest.json", share / "assets/catalog-art/manifest.json")
    copy(ROOT / "assets/passive-tree/hub-rewards.json", share / "assets/hub-rewards.json")
    hub_art = ROOT / "assets/passive-tree"
    portraits = json.loads((hub_art / "hub-portraits.json").read_text())
    if portraits.get("schema") != 1:
        raise ValueError("unrecognized passive hub portrait manifest")
    for portrait in portraits["entries"]:
        relative = portrait["file"]
        if not re.fullmatch(r"hub-infernalist\.webp|portraits/[a-z0-9-]+\.webp", relative):
            raise ValueError(f"unverified portrait path: {relative}")
        if checksum(hub_art / relative) != portrait["sha256"]:
            raise ValueError(f"bundled portrait has changed: {relative}")
    # Public attribution only; image bytes are already embedded in Exile Loom.
    copy(hub_art / "hub-portraits.json", bundle / "hub-portraits.json")
    bonus = json.loads(original_file(hub_art / "bonus/manifest.json").read_text())
    if bonus.get("schema") != 1 or len(bonus.get("entries", {})) != 39:
        raise ValueError("unrecognized passive reward art manifest")
    for relative, meta in bonus["entries"].items():
        if not re.fullmatch(r"(?:a[1-5][a-z]+|unknown)\.webp", relative):
            raise ValueError(f"unverified reward art path: {relative}")
        if checksum(hub_art / "bonus" / relative) != meta["sha256"]:
            raise ValueError(f"bundled reward art has changed: {relative}")
    copy(hub_art / "bonus/manifest.json", bundle / "hub-bonus-icons.json")
    copy(ROOT / "assets/passive-tree/HUB_ART.md", bundle / "PASSIVE-HUB-ART.md")
    for filename in ("LICENSE", "README.md"):
        copy(ROOT / "assets/patch-provider/dat-schema" / filename,
             share / "assets/patch-provider/dat-schema" / filename)
    if layouts is not None:
        copy_layouts(layouts, share / "layouts")
    write(bundle / "BUNDLE-METADATA.json", json.dumps({
        "application_id": APP_ID,
        "architecture": arch,
        "catalog_release": DATASET,
        "desktop_elf_sha256": checksum(bundle / "libexec/demon-magus"),
        "mcp_elf_sha256": checksum(bundle / "libexec/demon-planner-mcp") if mcp_binary else None,
        "derived_layouts": layouts is not None,
        "purpose": "private local QA",
        "schema": 1,
    }, sort_keys=True, indent=2) + "\n")
    if source_revision is not None:
        write(bundle / "SOURCE-COMMIT", source_revision + "\n")
    files = sorted(p for p in bundle.rglob("*") if p.is_file())
    write(bundle / "SHA256SUMS", "".join(f"{checksum(p)}  {p.relative_to(bundle).as_posix()}\n" for p in files))
    return arch


def archive(bundle, target):
    # Sort, zero timestamps, numerical ownership and normalized perms. Binary
    # bytes are supplied by Cargo or the caller and are not rewritten.
    with (
        target.open("xb") as file,
        gzip.GzipFile(filename="", fileobj=file, mode="wb", mtime=0) as zipped,
        tarfile.open(fileobj=zipped, mode="w", format=tarfile.USTAR_FORMAT) as tar,
    ):
        for p in [bundle, *sorted(bundle.rglob("*"))]:
            name = (Path(BUNDLE) / p.relative_to(bundle)).as_posix()
            m = tar.gettarinfo(str(p), name)
            m.uid = m.gid = m.mtime = 0
            m.uname = m.gname = ""
            m.mode = 0o755 if (p.is_dir() or p.parent.name in {"bin", "libexec"}) else 0o644
            if m.isfile():
                with p.open("rb") as data:
                    tar.addfile(m, data)
            elif m.isdir():
                tar.addfile(m)
            else:
                raise ValueError(f"unexpected archive entry: {p}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--binary", type=Path, help="already-built native desktop executable")
    source.add_argument("--build", action="store_true", help="build release ELF using only cached locked Cargo dependencies")
    parser.add_argument("--mcp-binary", type=Path, help="optionally include a prebuilt read-only MCP executable")
    parser.add_argument("--layouts", type=Path, help="optionally include validated class and passive projections")
    parser.add_argument("--output-root", type=Path, help="must not exist; default is a fresh private temp directory")
    parser.add_argument("--no-archive", action="store_true", help="stage the directory only")
    parser.add_argument("--source-revision", help="full Git revision supplied by the clean-checkout release gate")
    args = parser.parse_args()
    if args.source_revision and not re.fullmatch(r"[a-f0-9]{40}|[a-f0-9]{64}", args.source_revision):
        parser.error("--source-revision must be a full Git object ID")
    binary = args.binary
    if args.build:
        if args.mcp_binary:
            parser.error("--build already compiles the packaged MCP; do not pass --mcp-binary")
        with tempfile.TemporaryDirectory(prefix="demon-magus-release-build-") as target:
            env = dict(os.environ, CARGO_TARGET_DIR=target)
            subprocess.run(["cargo", "build", "--locked", "--offline", "--release", "-p", "desktop", "-p", "demon-planner-mcp"], cwd=ROOT, env=env, check=True)
            args.mcp_binary = Path(target) / "release/demon-planner-mcp"
            return package(args, Path(target) / "release/desktop")
    return package(args, binary)


def package(args, binary):
    if args.output_root:
        out = args.output_root.absolute()
        out.mkdir(mode=0o700, exist_ok=False)
    else:
        out = Path(tempfile.mkdtemp(prefix="demon-magus-package-"))
    bundle = out / BUNDLE
    arch = stage(binary, ROOT / "data" / DATASET, ROOT / "assets/preview", bundle, args.mcp_binary, args.layouts, args.source_revision)
    print(f"Staged private bundle: {bundle}")
    if not args.no_archive:
        result = out / f"{BUNDLE}-{arch}.tar.gz"
        archive(bundle, result)
        print(f"Archive SHA-256: {checksum(result)}  {result}")
    print(f"Launch: {bundle / 'bin/demon-magus'}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, sqlite3.Error, subprocess.CalledProcessError) as err:
        raise SystemExit(f"Bundle staging failed: {err}")
