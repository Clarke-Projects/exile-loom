#!/usr/bin/env python3
"""Verify native basic-action timing against the exact pinned PoB2 actor and action data."""
import argparse
import hashlib
import json
import tarfile
from pathlib import Path

from export_minion_basic_hits import OUT, PINS, ROWS, block, names, scalar


def verify(minions: Path, archive: Path) -> None:
    raw = minions.read_bytes()
    if hashlib.sha256(raw).hexdigest() != PINS["Minions.lua"]:
        raise ValueError("Pinned Minions.lua mismatch")
    with tarfile.open(archive, "r:gz") as tf:
        sources = {}
        for file in ("minion.lua", "act_int.lua", "act_dex.lua"):
            member = tf.extractfile(f"pob/src/Data/Skills/{file}")
            if member is None:
                raise ValueError(f"Missing source {file}")
            data = member.read()
            if hashlib.sha256(data).hexdigest() != PINS[file]:
                raise ValueError(f"Pinned source mismatch: {file}")
            sources[file] = data.decode()
    rows = json.loads(OUT.read_text())["rows"]
    for name, file, grant, actor, basic, _, _, _ in ROWS:
        definition = block(raw.decode(), "minions", actor)
        action = block(sources["minion.lua"], "skills", basic)
        if names(block(sources[file], "skills", grant), "minionList") != [actor]:
            raise ValueError(f"Changed grant ownership: {grant}")
        if names(definition, "skillList")[0] != basic or "[SkillType.Attack] = true" not in action:
            raise ValueError(f"Changed basic action: {actor}")
        if "baseDamageIgnoresAttackSpeed = true" not in definition or "name = \"Basic Attack\"" not in action:
            raise ValueError(f"Changed actor/action semantics: {actor}")
        expected = scalar(definition, "attackTime")
        row = rows[name]
        if row["actor"] != actor or row["action"] != basic or row["seconds"] != expected or expected <= 0:
            raise ValueError(f"Checked action time mismatch: {actor}")
        print(f"{name} / {actor} / {basic}: base {expected:g}s; no AI cadence inferred")


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("minions", type=Path)
    p.add_argument("archive", type=Path)
    args = p.parse_args()
    verify(args.minions, args.archive)


if __name__ == "__main__":
    main()
