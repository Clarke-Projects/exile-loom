#!/bin/sh
# QA an already staged native bundle without touching real user planner data.
set -eu
bundle=$(readlink -f -- "${1:?Usage: sh tools/smoke_linux_bundle.sh STAGED-BUNDLE-DIR}")
work=$(mktemp -d "${TMPDIR:-/tmp}/demon-magus-bundle-smoke-XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT HUP INT TERM
mkdir "$work/cwd outside checkout" "$work/config" "$work/cache" "$work/data" "$work/state"
export XDG_CONFIG_HOME="$work/config" XDG_CACHE_HOME="$work/cache" XDG_DATA_HOME="$work/data"
export XDG_STATE_HOME="$work/state"
export GTK_THEME="${GTK_THEME:-Breeze}" GSK_RENDERER="${GSK_RENDERER:-cairo}"
export GTK_A11Y=none GIO_USE_VFS=local G_DEBUG=fatal-warnings
# Inherited overrides must not leak into package launches.
export DEMON_DATA_DIR=/dev/null DEMON_ASSET_DIR=/dev/null

(cd "$bundle" && sha256sum --strict -c SHA256SUMS > "$work/checksums")
if command -v desktop-file-validate >/dev/null 2>&1; then
    desktop-file-validate "$bundle/share/applications/io.github.demonmagus.Planner.desktop"
fi
cd "$work/cwd outside checkout"
ln -s -- "$bundle/bin/demon-magus" 'Launch planner'
if command -v strace >/dev/null 2>&1; then
    run_status=0
    timeout 30 strace -f -qq -e trace=open,openat,openat2 -s 512 -o "$work/opens" './Launch planner' --smoke >"$work/app.log" 2>&1 || run_status=$?
else
    run_status=0
    timeout 30 './Launch planner' --smoke >"$work/app.log" 2>&1 || run_status=$?
fi
cat "$work/app.log"
test "$run_status" -eq 0
grep -q 'Native GTK window rendered and cycled through' "$work/app.log"
test -f "$XDG_DATA_HOME/demon-magus/builds-v1.sqlite"
if test -f "$work/opens"; then
    python3 - "$work/opens" "$bundle" <<'PY'
from pathlib import Path
import re
import sys
trace, bundle = map(Path, sys.argv[1:])
opened = []
for line in trace.read_text(errors="replace").splitlines():
    m = re.search(r'"([^"]+)"[^\n]*\) += +[0-9]+$', line)
    if m:
        opened.append(m.group(1))
assets = str(bundle / "share/demon-magus/assets/preview") + "/"
data = str(bundle / "share/demon-magus/data") + "/"
for required in [
    lambda p: p == assets + "banner.png",
    lambda p: p.startswith(assets + "gear-"),
    lambda p: p.startswith(assets + "gem-"),
    lambda p: p.startswith(data) and p.endswith("/tree-graph.sqlite"),
]:
    if not any(map(required, opened)):
        raise SystemExit("Packaged runtime file was not observed as a successful open.")
for path in opened:
    if path.startswith((assets, data)):
        continue
    if "/assets/preview/" in path or "/data/poe2-1.0.0.4-native-seed-v1/" in path:
        raise SystemExit("Unexpected open of checkout preview/data: " + path)
print("Trace verified packaged banner, gear art, gem art and tree database; no checkout reads.")
PY
else
    printf 'strace unavailable; did not audit individual file opens.\n'
fi
if test -x "$bundle/bin/demon-planner-mcp"; then
    python3 - "$bundle/bin/demon-planner-mcp" <<'PYMCP'
import json
import subprocess
import sys
messages = [
    dict(jsonrpc="2.0", id=1, method="initialize", params=dict(protocolVersion="2025-11-25", capabilities={}, clientInfo={"name": "local-smoke", "version": "1"})),
    dict(jsonrpc="2.0", method="notifications/initialized"),
    dict(jsonrpc="2.0", id=2, method="tools/list", params={}),
    dict(jsonrpc="2.0", id=3, method="tools/call", params={"name": "catalog_lookup", "arguments": {"module":"skills", "mode":"name", "value":"Entangle", "limit":1}}),
]
response = subprocess.run([sys.argv[1]], input="".join(json.dumps(msg)+"\n" for msg in messages), capture_output=True, check=True, timeout=30, text=True)
replies = {reply["id"]: reply for reply in map(json.loads, response.stdout.splitlines())}
assert replies[1]["result"]["protocolVersion"] == "2025-11-25"
assert {t["name"] for t in replies[2]["result"]["tools"]} == {"planned_profile", "planned_calculations", "catalog_lookup"}
row, = replies[3]["result"]["structuredContent"]["entries"]
assert row["name"] == "Entangle" and row["id"].endswith("SkillGemEntangle")
print("Packaged stdio MCP opened the relocated verified catalog and found exact Entangle.")
PYMCP
fi
printf 'Packaged GTK smoke passed from a directory outside the checkout with isolated XDG data.\n'
