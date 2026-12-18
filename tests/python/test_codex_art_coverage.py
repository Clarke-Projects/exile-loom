"""Codex accepts only an exact source and the pinned image bytes."""
import hashlib
import json
import sqlite3

from codex_art_coverage import MODULES, audit
from PIL import Image


def test_readable_but_wrong_art_is_not_verified(tmp_path):
    seed = tmp_path / "seed"
    seed.mkdir()
    art = tmp_path / "art"
    scope = art / "poe2-gear"
    scope.mkdir(parents=True)
    rel = "poe2-gear/2c5a98c410b8c981d107.webp"
    bitmap = art / rel
    source = "https://repoe-fork.github.io/poe2/Art/ExactItem.webp"
    Image.new("RGB", (105, 212), "cyan").save(bitmap)
    record = {"source": source, "sha256": hashlib.sha256(bitmap.read_bytes()).hexdigest()}
    (art / "manifest.json").write_text(json.dumps({
        "schema": 1, "verified_bindings": {rel: record},
    }))
    for mod in MODULES:
        with sqlite3.connect(seed / (mod + ".sqlite")) as handle:
            handle.execute("CREATE TABLE entries (id, name, category, detail_json)")
            if mod == "base-items":
                for id, url in [("known", source), ("wrong-source", source + ".different")]:
                    handle.execute("INSERT INTO entries VALUES (?, ?, ?, ?)", (
                        id, "Exact", "Life Flasks",
                        json.dumps({"art": "assets/" + rel, "artSource": url}),
                    ))
    before = audit(seed, art)
    assert before["decoded_distinct_assets"] == 1
    assert before["modules"]["base-items"]["broken_bindings"][0]["id"] == "wrong-source"
    assert not before["manifest_without_catalog_binding"]
    # A same-size, readable WebP is not interchangeable art.
    Image.new("RGB", (105, 212), "red").save(bitmap)
    wrong = audit(seed, art)
    assert wrong["decoded_distinct_assets"] == 0
    assert "SHA-256" in wrong["modules"]["base-items"]["broken_bindings"][0]["reason"]
