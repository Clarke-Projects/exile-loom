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
SOURCE_SHA = "9f06d1ece1ec7e3b9b52d8dc8ea756caa0054a656259759fa9039288d6302d72"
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

def graph_relations(graph, c):
    def canonical(raw):
        return json.dumps(raw, sort_keys=True, ensure_ascii=False, separators=(",", ":"))

    def number(x):
        return x if type(x) in (int, float) else None

    def text(x, default=None):
        return x if isinstance(x, str) else default

    def kind(node):
        for flag, name in (("isKeystone", "keystone"), ("isMastery", "mastery"),
                           ("isJewelSocket", "socket"), ("isNotable", "notable")):
            if node.get(flag) is True:
                return name
        return "other"

    nodes = graph["nodes"]
    expected_nodes = {
        (key, text(n.get("name"), ""), number(n.get("x")), number(n.get("y")),
         kind(n), text(n.get("ascendancyId")), canonical(n))
        for key, n in nodes.items()
    }
    present_nodes = {
        (key, name, x, y, node_kind, ascendancy, canonical(json.loads(raw)))
        for key, name, x, y, node_kind, ascendancy, raw
        in c.execute("select id,name,x,y,kind,ascendancy,raw from nodes")
    }
    expected_edges = set()
    for a, node in nodes.items():
        for key in ("in", "out"):
            for b in node.get(key, []):
                if not isinstance(b, str):
                    raise ValueError(f"Passive {a} has a non-string edge endpoint")
                if b not in nodes:
                    raise ValueError(f"Passive {a} references missing endpoint {b}")
                if a != b:
                    expected_edges.add(tuple(sorted((a, b))))
    present_edges = set(c.execute("select a,b from edges"))
    expected_groups = {(key, canonical(raw)) for key, raw in graph["groups"].items()}
    present_groups = {(key, canonical(json.loads(raw)))
                      for key, raw in c.execute("select id,raw from groups")}
    expected_classes = {(v["name"], canonical(v)) for v in graph["classes"]}
    present_classes = {(key, canonical(json.loads(raw)))
                       for key, raw in c.execute("select name,raw from class_index")}
    return {
        "tree-nodes": relation(expected_nodes, present_nodes, lambda row: row[0]),
        "tree-edges": relation(expected_edges, present_edges, lambda row: " / ".join(row)),
        "tree-groups": relation(expected_groups, present_groups, lambda row: row[0]),
        "tree-classes": relation(expected_classes, present_classes, lambda row: row[0]),
    }


def pool_relations(seed, pool_db):
    def ids(domains):
        out = set()
        for domain in domains:
            with open_db(seed / f"{domain}.sqlite") as c:
                out.update(row[0] for row in c.execute("select id from entries"))
        return out

    bases = ids(("base-items",))
    mods = ids(("prefixes", "suffixes", "special-mods"))
    base_links = list(pool_db.execute("select base_id,pool_id from base_pool"))
    affix_links = list(pool_db.execute("select pool_id,mod_id from pool_mods"))
    linked_pools = {pool for _, pool in base_links}
    defined_pools = {pool for pool, _ in affix_links}
    unlisted = sorted(base for base, _ in base_links if base not in bases)
    unresolved_mods = {mod for _, mod in affix_links if mod not in mods}
    return {
        "base_pool_links": len(base_links),
        "noncatalog_base_ids": unlisted,
        "affix_pool_rows": len(affix_links),
        "unresolved_affix_rows": sum(mod in unresolved_mods for _, mod in affix_links),
        "unresolved_affix_ids": sorted(unresolved_mods, key=repr),
        "linked_pools_without_rows": sorted(linked_pools - defined_pools, key=repr),
        "unused_pools": sorted(defined_pools - linked_pools, key=repr),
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
            pools = pool_relations(seed, pool_db)
    graph = json.loads(raw_tree)
    with open_db(seed / "tree-graph.sqlite") as c:
        exact.update(graph_relations(graph, c))
    return {
        "dataset": manifest["id"], "source_sha256": SOURCE_SHA, "tree_content_sha256": TREE_SHA,
        "projected_source_records": exact, "native_art_coverage": binding,
        "pool_cross_references": pools,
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
