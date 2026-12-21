#!/usr/bin/env python3
"""Verify exact granted-skill identities across the pinned GGG tree and RePoE."""
import argparse
import base64
import binascii
import hashlib
import json
import re
import sqlite3
import tarfile
from collections import defaultdict
from contextlib import closing
from pathlib import Path
from typing import Any
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parents[1]
PINS = {
    # tree-graph.sqlite carries the skill_overrides table since the 0.2.0
    # per-class effect-resolution fix (schema 2); the four semantic tables
    # (nodes/edges/groups/class_index) are byte-identical to the pre-fix seed.
    "tree-graph.sqlite": "225083164e3dbd15af3fd64830c63d850169d89d1fccb6db6550360dcb6bca11",
    "skill-gems.sqlite": "c803d4317e5f9eb8d001bfd52ca00e765b2844f370105ebd7a95f288fbf91478",
    "rep-skill_gems.min.json": "f123f38a9aad62c1836d90b57a8b0290ff047dd8169fca370e5a7618d936f1a8",
}
CDN_PATH = re.compile(r"2DArt/SkillIcons/[A-Za-z0-9_]+")
SOURCE_ICON = re.compile(r"Art/(2DArt/SkillIcons)/(?:4k/)?([A-Za-z0-9_]+)\.dds")


def checked(data: bytes, source: str) -> bytes:
    if hashlib.sha256(data).hexdigest() != PINS[source]:
        raise ValueError(f"{source}: source pin mismatch")
    return data


def pinned_db(path: Path) -> sqlite3.Connection:
    checked(path.read_bytes(), path.name)
    return sqlite3.connect(path.resolve().as_uri() + "?mode=ro&immutable=1", uri=True)


def grant_art(url: str) -> str | None:
    parsed = urlsplit(url)
    if parsed.scheme != "https" or parsed.netloc != "web.poecdn.com":
        return None
    match = re.fullmatch(r"/gen/image/([A-Za-z0-9_-]+)/[a-f0-9]+/[^/]+\.png", parsed.path)
    if not match:
        return None
    token = match[1]
    try:
        box = json.loads(base64.b64decode(token + "=" * (-len(token) % 4), altchars=b"-_", validate=True))
    except (ValueError, UnicodeDecodeError, binascii.Error):
        return None
    if not isinstance(box, list) or len(box) != 3 or not isinstance(box[2], dict) or box[2].get("realm") != "poe2":
        return None
    key = box[2].get("k")
    return key if isinstance(key, str) and CDN_PATH.fullmatch(key) else None


def project(seed: Path, archive: Path) -> dict[str, Any]:
    source_name = "rep-skill_gems.min.json"
    with tarfile.open(archive, "r:gz") as source:
        gem_file = source.extractfile(source_name)
        if gem_file is None:
            raise ValueError(f"missing {source_name}")
        with gem_file:
            gems = json.loads(checked(gem_file.read(), source_name))
    with closing(pinned_db(seed / "skill-gems.sqlite")) as db:
        native = {
            gem_id: json.loads(raw)
            for gem_id, raw in db.execute("SELECT id, detail_json FROM entries")
        }
    by_art: dict[str, list[tuple[str, list[str]]]] = defaultdict(list)
    for gem_id, row in gems.items():
        icon = SOURCE_ICON.fullmatch(row.get("icon_dds_file", ""))
        pinned = native.get(gem_id, {})
        action_ids = row.get("grants_skills", [])
        if (
            row.get("gem_type") == "active" and icon and pinned.get("state") == "released"
            and action_ids and len(action_ids) == len(set(action_ids))
            and set(action_ids) == {effect["id"] for effect in pinned.get("effects", [])}
        ):
            by_art["/".join(icon.groups())].append((gem_id, action_ids))
    checked_grants = []
    unresolved = []
    with closing(pinned_db(seed / "tree-graph.sqlite")) as db:
        for node_id, raw in db.execute("SELECT id,raw FROM nodes WHERE ascendancy IS NOT NULL ORDER BY id"):
            node = json.loads(raw)
            # A selected effect is required even if GGG also includes a
            # parent tooltip (Into the Shadows). Never auto-activate that row.
            if node.get("isMultipleChoiceVariant") is True:
                potential = [(choice["effect"], choice.get("grantedSkill")) for choice in node["variantEffects"]]
            else:
                potential = [(None, node.get("grantedSkill"))]
            for effect_id, grant in potential:
                if not grant:
                    continue
                art = grant_art(grant.get("gemSkill", ""))
                candidates = by_art.get(art, []) if art is not None else []
                key = {"node_id": node_id, "effect_id": effect_id, "ascendancy_id": node["ascendancyId"]}
                if len(candidates) != 1:
                    unresolved.append({**key, "reason": "missing indexed asset" if not candidates else "ambiguous indexed asset"})
                    continue
                gem_id, action_ids = candidates[0]
                checked_grants.append({
                    **key, "asset": art, "official_icon": grant["gemSkill"],
                    "gem_id": gem_id, "action_ids": action_ids,
                })
    return {"schema": 1, "source_sha256": PINS, "checked_grants": checked_grants, "unresolved": unresolved}


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--seed", type=Path, default=ROOT / "data/poe2-1.0.0.4-native-seed-v1")
    p.add_argument("--archive", type=Path, default=ROOT.parent / "My build/poe2-data/source_snapshot.tar.gz")
    p.add_argument("--output", type=Path, default=ROOT / "docs/evidence/ascendancy-skill-grants-1.0.0.4.json")
    p.add_argument("--check", action="store_true")
    args = p.parse_args()
    output = json.dumps(project(args.seed, args.archive), sort_keys=True, indent=2) + "\n"
    if args.check:
        if args.output.read_text(encoding="utf-8") != output:
            raise SystemExit("ascendancy grant evidence changed")
    else:
        args.output.write_text(output, encoding="utf-8")


if __name__ == "__main__":
    main()
