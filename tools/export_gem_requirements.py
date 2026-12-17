#!/usr/bin/env python3
"""Extract exact equip requirements from reproducible PoB2 and RePoE pins.

Obtain v0.26.0 src/Data/Gems.lua from PathOfBuildingCommunity/PathOfBuilding-PoE2
and pass its path. No network is needed by this script.
"""
import argparse
import hashlib
import json
import re
import sqlite3
import tarfile
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
LEGACY = ROOT.parent / "My build"
RELEASE = ROOT / "data/poe2-1.0.0.4-native-seed-v1"
OUT = ROOT / "assets/preview/gem-requirements.json"
GEMS_SHA = "d9c7d090de75bb19af9b77a2aaf2ad89e5de6c36653a6e8fac894710013b702b"
RAW_SHA = "f123f38a9aad62c1836d90b57a8b0290ff047dd8169fca370e5a7618d936f1a8"
POB_FILES = {
    "act_str": "038f31f8e3b7d2d8506d742900a4aa62391d48116c259bd154703efb5f18b1ee",
    "act_int": "3b56617bca91bb4b656bd8db25e9ed1bdd53cc8828cf2c8cfe214b06b0f5c666",
    "act_dex": "dc44a042b5979f89d3c7fc791000324af0cbb4578d2c45d34e334b3f509559e1",
    "other": "7df28949cdf4112ee7bcb9089d80b242e2d122007c1eb571ba799806a82ad6a6",
    "minion": "cb506cc85bb26364f7d44bec522ace7dfe2e82d1bdb02340fd8468dffbf61ccd",
    "sup_str": "8705d533b66f3e7d11015322e6944ed857563ede114ab46cb3718083586098ce",
    "sup_int": "231e91fe586468f39b30bb25901595c695d301944286d2217a4d4b59dc963200",
    "sup_dex": "e91ac18bc49973a7016b47465c8ace1cb7ecac362fb45cacc02cd21aa1992652",
}


def checked(raw, expected):
    assert hashlib.sha256(raw).hexdigest() == expected
    return raw


def member(archive, name, sha):
    raw = archive.extractfile(name)
    assert raw is not None, name
    return checked(raw.read(), sha)


def load_curves():
    curves = {}
    ambiguous = set()
    with tarfile.open(LEGACY / "skill-editor/pob-skill-sources.tar.gz") as archive:
        for stem, sha in POB_FILES.items():
            text = member(archive, f"pob/src/Data/Skills/{stem}.lua", sha).decode()
            for effect, block in re.findall(
                r'^skills\["([^"]+)"\]\s*=\s*\{(.*?)^\}', text, re.DOTALL | re.MULTILINE
            ):
                levels = re.search(r"^\tlevels = \{(.*?)^\t\}", block, re.DOTALL | re.MULTILINE)
                if levels:
                    pairs = re.findall(
                        r"^\s*\[(\d+)\] = \{[^\n]*?levelRequirement = (\d+),",
                        levels[1],
                        re.MULTILINE,
                    )
                    assert len({gem for gem, _ in pairs}) == len(pairs), effect
                    found = {int(gem): int(char) for gem, char in pairs}
                    if effect in curves and curves[effect] != found:
                        ambiguous.add(effect)
                    curves[effect] = found
    return {effect: levels for effect, levels in curves.items() if effect not in ambiguous}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pob-gems", type=Path, required=True)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    text = checked(args.pob_gems.read_bytes(), GEMS_SHA).decode()
    pob = defaultdict(list)
    for _, block in re.findall(r'^\t\["([^"]+)"\] = \{(.*?)^\t\},', text, re.DOTALL | re.MULTILINE):
        fields = dict(re.findall(
            r'^\t\t(gameId|grantedEffectId|reqStr|reqDex|reqInt|Tier|naturalMaxLevel)\s*=\s*(".*?"|\d+),',
            block, re.MULTILINE,
        ))
        if "gameId" in fields:
            pob[fields["gameId"].strip('"')].append(fields)

    with tarfile.open(LEGACY / "poe2-data/source_snapshot.tar.gz") as archive:
        raw = json.loads(member(archive, "rep-skill_gems.min.json", RAW_SHA))
    effects = load_curves()
    curves = []
    entries: dict[str, dict[str, list[int | str | list[int]]]] = {"skills": {}, "supports": {}}
    output = {"schema": 1, "catalog": "1.0.0.4", "pob": "v0.26.0",
              "source_sha256": {"Gems.lua": GEMS_SHA, "rep-skill_gems.min.json": RAW_SHA, **POB_FILES},
              "curves": curves, **entries}
    coverage = Counter()
    for module, target in [("skill-gems", "skills"), ("support-gems", "supports")]:
        with sqlite3.connect((RELEASE / f"{module}.sqlite").resolve().as_uri() + "?mode=ro", uri=True) as db:
            for gem_id, detail in db.execute("SELECT id,detail_json FROM entries ORDER BY id"):
                gem = raw[gem_id]
                catalog = json.loads(detail)
                active = target == "skills"
                first = gem["crafting_level"] if active else 1
                if catalog["state"] != "released" or active and not (
                    1 <= first <= 20 and gem.get("crafting_types")
                ):
                    continue
                coverage[target + " source"] += 1
                weights = [gem["requirement_weights"][k] for k in ("strength", "dexterity", "intelligence")]
                assert catalog["weights"] == gem["requirement_weights"], gem_id
                matches = []
                for p in pob[gem_id]:
                    effect = p.get("grantedEffectId", "").strip('"')
                    if effect not in gem["grants_skills"] or weights != [
                        int(p.get("req" + key, -1)) for key in ("Str", "Dex", "Int")
                    ] or active and int(p["Tier"]) != first:
                        continue
                    natural_max = int(p["naturalMaxLevel"])
                    if not first <= natural_max <= 20:
                        continue
                    levels = [effects.get(effect, {}).get(i) for i in range(first, natural_max + 1)]
                    if all(n is not None and 0 <= n <= 100 for n in levels):
                        matches.append((effect, natural_max, levels))
                if len(matches) != 1:
                    continue
                effect, natural_max, levels = matches[0]
                coverage[target + " verified"] += 1
                if levels not in curves:
                    curves.append(levels)
                entries[target][gem_id] = [first, natural_max, curves.index(levels), weights, effect]
    result = json.dumps(output, sort_keys=True, separators=(",", ":"), ensure_ascii=False) + "\n"
    if args.check:
        assert OUT.read_text() == result, "requirement export changed"
    else:
        OUT.write_text(result)
    print(dict(coverage))


if __name__ == "__main__":
    main()
