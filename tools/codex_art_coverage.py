#!/usr/bin/env python3
"""Read the installed catalog and verify offline art bindings, without loading user settings."""
import argparse
from collections import Counter
import json
from pathlib import Path
import re
import sqlite3

try:
    from PIL import Image
except ImportError as e:
    raise SystemExit("Install Pillow to verify decoding and native artwork dimensions.") from e

BINDING = re.compile(r"assets/(poe2-(?:gear|gems|codex)/[0-9a-f]{19,20}\.webp)\Z")
MODULES = ("base-items", "uniques", "prefixes", "suffixes", "special-mods",
           "skill-gems", "support-gems", "augments", "reference")
SIZES = {"Codex thumbnail": 32, "Codex detail": 150, "gem card": 40,
         "equipment socket": 17, "editor socket": 28}

def audit(seed, art):
    images = {}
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
                if rel not in images:
                    try:
                        path = (art / rel).resolve(strict=True)
                        if not path.is_relative_to(art):
                            raise ValueError("outside artwork root")
                        with Image.open(path) as image:
                            image.load()
                            if image.format != "WEBP":
                                raise ValueError("not WebP")
                            images[rel] = image.size
                    except (OSError, ValueError):
                        images[rel] = None
                dims = images[rel]
                if dims is None:
                    bad.append({**example, "binding": binding, "reason": "missing/unreadable file"})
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
    return {"modules": report, "decoded_distinct_assets": sum(v is not None for v in images.values()),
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
    raise SystemExit(any(m["broken_bindings"] for m in data["modules"].values()))
