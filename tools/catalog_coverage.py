#!/usr/bin/env python3
"""Compare the native seed projection to its exact pinned source, read-only."""
import argparse
import gzip
import hashlib
import json
from pathlib import Path
import sqlite3

ROOT = Path(__file__).resolve().parents[1]
SEED = "poe2-1.0.0.4-native-seed-v1"
SOURCE_SHA = "b7c6a17005d01c080b89b3f8cc30fdbf6332ba503fbcbc7cb20088e118425195"
TREE_SHA = "765bcfa6f95d7361d8f0dbd820a38b32fe0a02ecf616bfbac75eba4b8e0f5966"
DOMAINS = {
    "base-items": "kind='Base items'",
    "uniques": "kind='Uniques'",
    "prefixes": "kind='Modifiers' and category='Prefix'",
    "suffixes": "kind='Modifiers' and category='Suffix'",
    "special-mods": "kind='Modifiers' and category not in ('Prefix','Suffix')",
    "skill-gems": "kind in ('Skills','Spirit gems')",
    "support-gems": "kind='Supports'",
    "augments": "kind='Augments'",
    "reference": "kind in ('Reference data','Other gems')",
}

def open_db(path):
    return sqlite3.connect(path.resolve(strict=True).as_uri() + "?mode=ro&immutable=1", uri=True)

def sha(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()

def relation(left, right, example=repr):
    missing, extra = left - right, right - left
    return {
        "expected": len(left), "present": len(right),
        "missing_or_changed": len(missing), "extra_or_changed": len(extra),
        "missing_examples": sorted(map(example, missing))[:5],
        "extra_examples": sorted(map(example, extra))[:5],
    }

def audit(seed, source, tree, art):
    manifest = json.loads((seed / "manifest.json").read_text())
    if sha(source) != SOURCE_SHA or manifest["catalog_sha256"] != SOURCE_SHA:
        raise ValueError("Pinned catalog source digest does not match")
    with gzip.open(tree, "rb") as f:
        raw_tree = f.read(12_000_001)
    if hashlib.sha256(raw_tree).hexdigest() != TREE_SHA or manifest["tree_content_sha256"] != TREE_SHA:
        raise ValueError("Pinned tree source digest does not match")
    for filename, digest in manifest["files"].items():
        if Path(filename).name != filename or sha(seed / filename) != digest:
            raise ValueError(f"Native module checksum mismatch: {filename}")

    exact = {}
    binding = {}
    with open_db(source) as source_db:
        for domain, query in DOMAINS.items():
            left = set(source_db.execute("select * from entries where " + query))
            with open_db(seed / f"{domain}.sqlite") as c:
                right = set(c.execute("select * from entries"))
            exact[domain] = relation(left, right, lambda row: row[0])
            if domain not in ("base-items", "uniques", "skill-gems", "support-gems", "augments"):
                continue
            paths = [json.loads(row[4]).get("art") for row in right]
            paths = [p for p in paths if isinstance(p, str) and p.startswith("assets/")]
            valid = [p for p in paths
                     if len(Path(p).parts) == 3 and ".." not in Path(p).parts
                     and (art / p.removeprefix("assets/")).is_file()]
            binding[domain] = {
                "records": len(right), "art_binding_records": len(paths),
                "packaged_art_records": len(valid),
                "binding_without_local_asset": len(paths) - len(valid),
                "records_without_usable_art": len(right) - len(valid),
            }
        with open_db(seed / "item-pools.sqlite") as pool_db:
            for table in ("base_pool", "pool_mods"):
                # Counters preserve repeated rows as well as native identity.
                from collections import Counter
                left = Counter(source_db.execute(f"select * from {table}"))
                right = Counter(pool_db.execute(f"select * from {table}"))
                delta = relation(set(left), set(right))
                delta.update(expected_rows=left.total(), present_rows=right.total(),
                             missing_rows=(left-right).total(), extra_rows=(right-left).total())
                exact[table] = delta
    graph = json.loads(raw_tree)
    with open_db(seed / "tree-graph.sqlite") as c:
        for name, table in (("nodes", "nodes"), ("groups", "groups")):
            exact["tree-" + name] = relation(set(graph[name]), {r[0] for r in c.execute(f"select id from {table}")}, str)
        exact["tree-classes"] = relation(
            {obj["name"] for obj in graph["classes"]},
            {r[0] for r in c.execute("select name from class_index")}, str)
    return {
        "dataset": manifest["id"], "source_sha256": SOURCE_SHA, "tree_content_sha256": TREE_SHA,
        "projected_source_records": exact, "native_art_coverage": binding,
        "not_proven_by_seed_equality": [
            "Current live game patch completeness",
            "Complete Spectre bindability and minion action/defence fields",
            "Complete campaign rewards or item legality across unsupported cases",
            "Field-level provenance and exhaustive filter vocabulary",
        ],
    }

if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--seed", type=Path, default=ROOT / "data" / SEED)
    cli.add_argument("--source", type=Path, default=ROOT.parent / "My build/poe2-data/poe2.sqlite")
    cli.add_argument("--tree", type=Path, default=ROOT / "sources/official-tree.json.gz")
    cli.add_argument("--art", type=Path, default=ROOT / "assets/catalog-art")
    args = cli.parse_args()
    report = audit(args.seed, args.source, args.tree, args.art)
    print(json.dumps(report, indent=2, sort_keys=True))
    raise SystemExit(any(
        row["missing_or_changed"] or row["extra_or_changed"] or row.get("missing_rows") or row.get("extra_rows")
        for row in report["projected_source_records"].values()
    ))
