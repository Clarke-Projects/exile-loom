#!/usr/bin/env python3
"""Bundle the local item tooltip capture used by the desktop Gear Diff."""
import hashlib
import json
from pathlib import Path

root = Path(__file__).resolve().parents[1]
source = root.parent / "My build" / "Demon-Magus-equipped-snapshot.json"
capture = source.read_bytes()
data = json.loads(capture)
fields = {
    "id", "name", "baseName", "rarity", "ilvl", "level", "properties", "innate", "lines",
    "evidence", "corrupted", "corruption", "grantedPassive", "granted", "sockets",
    "capture", "weaponSet",
}

def items(values):
    return {
        slot: {key: value for key, value in item.items() if key in fields}
        if isinstance(item, dict) else None
        for slot, item in values.items()
    }

# This is the separately recorded visual socket marker, not a catalog default
# for Bones of Ullr. Pin it to the same photographed pair as the HTML planner.
boot_evidence = (source.parent / "gear-editor" / "owned-ullr.json").read_bytes()
owned_boots = json.loads(boot_evidence)
for table in (data["slots"], data["current"]["slots"]):
    item = table.get("boots")
    if (item and item.get("id") == owned_boots.get("id")
             and item.get("evidence") == owned_boots.get("evidence")
             and "sockets" not in item and owned_boots.get("sockets") == [{"state": "unknown"}]):
        item["sockets"] = owned_boots["sockets"]


output = {
    "source_sha256": hashlib.sha256(capture).hexdigest(),
    "boot_socket_evidence_sha256": hashlib.sha256(boot_evidence).hexdigest(),
    "label": "In-game equipment · captured Set I",
    "slots": items(data["slots"]),
    "current": {
        "weaponSet": data["current"]["weaponSet"],
        "slots": items(data["current"]["slots"]),
        "omittedSlots": data["current"].get("omittedSlots", []),
    },
    "sheet": {
        "captured": data.get("sheet", {}).get("captured"),
        "stats": {key: value for key, value in data.get("stats", {}).items()
                  if key in {"level", "life", "es", "ward", "armour", "evasion", "mana", "spirit",
                             "spiritFree", "str", "dex", "int", "fire", "cold", "lightning", "chaos",
                             "fireCap", "coldCap", "lightningCap", "chaosCap",
                             "fireRaw", "coldRaw", "lightningRaw", "chaosRaw"}},
    },
}
destination = root / "assets" / "preview" / "in-game-equipment.json"
destination.write_text(json.dumps(output, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
