"""Regression tests for the first-party offline Python tooling."""

import hashlib
import io
import json
import tarfile

import pytest
from export_item_socket_caps import socket_caps
from export_minion_defence import actor_field, required_match
from source_archive import read_member
from stage_linux_bundle import BUNDLE, archive, elf_architecture


def test_socket_caps_require_exact_positive_integer_metadata():
    data = {
        "caps": {
            "Metadata/Items/Allowed": 3,
            "Metadata/Items/Boolean": True,
            "Metadata/Items/Float": 3.0,
            "Metadata/Items/TooMany": 7,
            "Metadata/Items/Zero": 0,
            "Unrelated": 2,
        }
    }
    raw = json.dumps(data)
    html = f'<script id="item-socket-data" type="application/json">{raw}</script>'
    assert socket_caps(html) == {
        "schema": 1,
        "source_section_sha256": hashlib.sha256(raw.encode()).hexdigest(),
        "caps": {"Metadata/Items/Allowed": 3},
    }


def test_socket_caps_does_not_read_an_unrelated_script():
    with pytest.raises(ValueError, match="missing the item-socket-data"):
        socket_caps('<script id="other" type="application/json">{"caps":{}}</script>')


def test_pinned_input_reader_accepts_only_regular_archive_members():
    contents = io.BytesIO()
    with tarfile.open(fileobj=contents, mode="w") as tar:
        regular = tarfile.TarInfo("pinned.json")
        data = b'{"value":7}'
        regular.size = len(data)
        tar.addfile(regular, io.BytesIO(data))
        symlink = tarfile.TarInfo("alias")
        symlink.type = tarfile.SYMTYPE
        symlink.linkname = regular.name
        tar.addfile(symlink)
    contents.seek(0)
    with tarfile.open(fileobj=contents) as tar:
        assert read_member(tar, "pinned.json") == data
        with pytest.raises(ValueError, match="regular source archive member: alias"):
            read_member(tar, "alias")
        with pytest.raises(KeyError, match="missing.json"):
            read_member(tar, "missing.json")


def test_minion_parsing_does_not_guess_at_missing_fields():
    assert actor_field("life", "  life = 1.5,", "Actor") == 1.5
    assert actor_field("armour", "", "Actor", 1) == 1
    with pytest.raises(ValueError, match="Required stat life absent for Actor"):
        actor_field("life", "  lifeFactor = 1,", "Actor")
    with pytest.raises(ValueError, match="Required source pattern absent: level table"):
        required_match(r"table = \{(.*)\}", "", "level table")


def test_bundle_verifies_filename_and_elf_architecture(tmp_path):
    binary = tmp_path / "desktop"
    binary.write_bytes(b"\x7fELF\x02\x01" + bytes(12) + (62).to_bytes(2, "little"))
    assert elf_architecture(binary) == "x86_64"
    alias = tmp_path / "alias"
    alias.symlink_to(binary)
    with pytest.raises(ValueError, match="expected regular file"):
        elf_architecture(alias)
    binary.write_bytes(b"\x7fELF\x02\x01" + bytes(12) + (183).to_bytes(2, "little"))
    assert elf_architecture(binary) == "aarch64"
    binary.write_bytes(b"ignored")
    with pytest.raises(ValueError, match="64-bit little-endian"):
        elf_architecture(binary)


def test_bundle_archive_is_reproducible_after_source_mtime_changes(tmp_path):
    bundle = tmp_path / "bundle"
    launch = bundle / "bin" / "exile-loom"
    launch.parent.mkdir(parents=True)
    launch.write_bytes(b"launcher")
    first = tmp_path / "first.tgz"
    second = tmp_path / "second.tgz"
    archive(bundle, first)
    launch.touch()
    archive(bundle, second)
    assert first.read_bytes() == second.read_bytes()
    with tarfile.open(first) as tar:
        entry = tar.getmember(f"{BUNDLE}/bin/exile-loom")
        assert entry.mode == 0o755
        assert (entry.uid, entry.gid, entry.mtime) == (0, 0, 0)
