#!/usr/bin/env python3
"""Read the installed catalog and verify offline art bindings, without loading user settings."""
import argparse
import hashlib
import io
import json
import re
import sqlite3
from collections import Counter
from pathlib import Path

try:
    from PIL import Image
except ImportError as e:
    raise SystemExit("Install Pillow to verify decoding and native artwork dimensions.") from e

BINDING = re.compile(r"assets/(poe2-(?:gear|gems|codex)/[0-9a-f]{19,20}\.webp)\Z")
MODULES = ("base-items", "uniques", "prefixes", "suffixes", "special-mods",
           "skill-gems", "support-gems", "augments", "reference")
SIZES = {"Codex thumbnail": 32, "Codex detail": 150, "gem card": 40,
         "equipment socket": 17, "editor socket": 28}

def check_bitmap(art, rel, record):
    path = art / rel
    if not path.resolve(strict=True).is_relative_to(art) or path.is_symlink():
        raise ValueError("outside root or symlinked artwork")
    payload = path.read_bytes()
    if hashlib.sha256(payload).hexdigest() != record["sha256"]:
        raise ValueError("asset bytes differ from the packaged manifest SHA-256")
    with Image.open(io.BytesIO(payload)) as image:
        if image.format != "WEBP":
            raise ValueError("asset is not WebP")
        image.load()
        return image.size


def audit(seed, art):
    art = art.resolve(strict=True)
    metadata = json.loads((art / "manifest.json").read_text())
    manifest = metadata.get("verified_bindings")
    if metadata.get("schema") != 1 or not isinstance(manifest, dict):
        raise ValueError("Unknown packaged artwork manifest format")
    images = {}
    failures = {}
    used = set()
    report = {}
    for module in MODULES:
        with sqlite3.connect((seed / (module + ".sqlite")).resolve(strict=True).as_uri()
                             + "?mode=ro&immutable=1", uri=True) as db:
            rows = db.execute("SELECT id,name,category,detail_json FROM entries")
            counts, bindings, small, generic = Counter(), Counter(), Counter(), Counter()
            missing, bad = [], []
            for stable_id, name, category, raw in rows:
                counts["records"] += 1
                row = json.loads(raw)
                binding = row.get("art")
                example = {"id": stable_id, "name": name, "category": category}
                if not binding:
                    counts["no_binding"] += 1
                    if module in {"base-items", "uniques", "skill-gems", "support-gems", "augments"}:
                        missing.append(example)
                    continue
                counts["has_binding"] += 1
                match = BINDING.fullmatch(binding) if isinstance(binding, str) else None
                if match is None:
                    bad.append({**example, "reason": "invalid binding"})
                    continue
                rel = match[1]
                bindings[rel] += 1
                used.add(rel)
                record = manifest.get(rel)
                if (not isinstance(record, dict)
                    or not isinstance(record.get("sha256"), str)
                    or not isinstance(record.get("source"), str)):
                    bad.append({**example, "binding": binding, "reason": "missing manifest record"})
                    continue
                if row.get("artSource") != record["source"]:
                    bad.append({**example, "binding": binding, "reason": "catalog/manifest source mismatch"})
                    continue
                if rel not in images and rel not in failures:
                    try:
                        images[rel] = check_bitmap(art, rel, record)
                    except (OSError, ValueError) as error:
                        failures[rel] = str(error)
                dims = images.get(rel)
                if dims is None:
                    bad.append({**example, "binding": binding, "reason": failures[rel]})
                    continue
                counts["decoded"] += 1
                for target, edge in SIZES.items():
                    for scale in (1, 2):
                        if max(dims) < edge * scale:
                            small[f"{target} {scale}×"] += 1
                source = (row.get("artSource") or "").rsplit("/", 1)[-1]
                if source.startswith("Blank"):
                    generic["explicit Blank* source"] += 1
                if source in ("Rolldodge.webp", "GameWarpRuneUniqueFragment.webp"):
                    generic[source] += 1
            report[module] = {
                **{k: counts[k] for k in ("records", "has_binding", "decoded", "no_binding")},
                "distinct_bound_assets": len(bindings),
                "records_below_target_longest_edge": dict(small),
                "generic_or_shared_exact_source": dict(generic),
                "missing_art_records": missing,
                "broken_bindings": bad,
            }
    return {"modules": report, "decoded_distinct_assets": len(images),
            "manifest_assets": len(manifest),
            "manifest_without_catalog_binding": sorted(set(manifest) - used),
            "decoded_originals_require_exact_manifest_bytes_and_source": True,
            "asset_folders": {parent.name: len(list(parent.glob("*.webp"))) for parent in art.iterdir()
                              if parent.is_dir() and parent.name.startswith("poe2-")}}

if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("bundle", type=Path, help="directory with the actual installed app bundle")
    args = cli.parse_args()
    share = args.bundle.resolve(strict=True) / "share" / "demon-magus"
    manifest, = (share / "data").glob("*/manifest.json")
    data = audit(manifest.parent, (share / "assets" / "catalog-art").resolve(strict=True))
    data["baseline_sha256"] = json.loads(manifest.read_text())["catalog_sha256"]
    data["source_commit"] = (args.bundle / "SOURCE-COMMIT").read_text().strip()
    print(json.dumps(data, indent=2, sort_keys=True))
    raise SystemExit(bool(data["manifest_without_catalog_binding"]) or
                     any(m["broken_bindings"] for m in data["modules"].values()))
