#!/usr/bin/env bash
# Real GTK frame-clock QA in a private Wayland compositor. Never falls back to
# the desktop's socket. Requires installed kwin_wayland, dbus-run-session,
# python3 and the project's pinned local catalog. Defaults to production GL.
set -euo pipefail
cd "$(dirname "$0")/.."
for dependency in kwin_wayland dbus-run-session python3; do
  if ! command -v "$dependency" >/dev/null; then echo "Missing isolated benchmark dependency: $dependency" >&2; exit 2; fi
done
D="$(mktemp -d)"
trap 'rm -rf -- "$D"' EXIT
mkdir -m 700 "$D/run"
mkdir "$D/config" "$D/data" "$D/cache"
cargo test --locked --offline -p desktop native_passive_perf --no-run >"$D/build.log" 2>&1 || { cat "$D/build.log" >&2; exit 1; }
BIN="$(sed -nE 's|^.*\((target/debug/deps/desktop-[^ ]+)\)$|\1|p' "$D/build.log" | tail -1)"
test -x "$BIN"
export XDG_RUNTIME_DIR="$D/run" XDG_CONFIG_HOME="$D/config" XDG_DATA_HOME="$D/data" XDG_CACHE_HOME="$D/cache"
export XDG_SESSION_TYPE=wayland WAYLAND_DISPLAY="" DISPLAY="" GTK_A11Y=none GIO_USE_VFS=local
export GSK_RENDERER="${PASSIVE_QA_RENDERER:-gl}"
if ! dbus-run-session -- bash -c '
kwin_wayland --virtual --width 1920 --height 1080 --socket poe2qa --no-lockscreen --no-global-shortcuts >"$1/compositor.log" 2>&1 &
K=$!
trap "kill $K 2>/dev/null || true" EXIT
for i in {1..100}; do test -S "$XDG_RUNTIME_DIR/poe2qa" && break; sleep .1; done
test -S "$XDG_RUNTIME_DIR/poe2qa" || exit 2
export WAYLAND_DISPLAY=poe2qa GDK_BACKEND=wayland PASSIVE_PERF=1
python3 - "$2" <<'"'"'PY'"'"' >"$1/result.log" 2>&1
import pathlib, resource, subprocess, sys, time
# Bound the test child itself during the run, not only after collecting its
# peak RSS. The original implementation is not eligible for an uncapped rerun.
cmd=[sys.argv[1],"native_passive_perf","--ignored","--test-threads=1","--nocapture"]
p=subprocess.Popen(cmd)
deadline=time.monotonic()+75
while p.poll() is None:
    try:
        stats=pathlib.Path(f"/proc/{p.pid}/status").read_text().splitlines()
        rss=next(int(l.split()[1]) for l in stats if l.startswith("VmRSS:"))
    except (OSError,StopIteration):
        rss=0
    if rss>768*1024 or time.monotonic()>deadline:
        p.kill()
        p.wait()
        print(f"PASSIVE_PERF guarded abort rss_kib={rss}")
        sys.exit(1)
    time.sleep(.025)
print(f"PASSIVE_PERF app_peak_rss_kib={resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss}")
sys.exit(p.returncode)
PY
' _ "$D" "$BIN" >"$D/dbus.log" 2>&1; then
  cat "$D/compositor.log" "$D/result.log" 2>/dev/null >&2
  exit 1
fi
python3 - "$D/result.log" <<'PY'
import os,re,sys
text=open(sys.argv[1]).read()
rows=re.findall(r"^PASSIVE_PERF phase=(\d+) frames=(\d+).* tick_to_paint_p95_ms=([\d.]+)",text,re.M)
rss=re.search(r"^PASSIVE_PERF app_peak_rss_kib=(\d+)",text,re.M)
for line in text.splitlines():
    if line.startswith("PASSIVE_PERF"): print(line)
limit=float(os.environ.get("PASSIVE_QA_P95_MS","16.7"))
if [int(a) for a,b,c in rows]!=[0,1,2] or any(int(b)!=70 for a,b,c in rows):
    sys.exit("Gate failed: expected 70 measured frames in each zoom band.")
if any(float(c)>limit for a,b,c in rows):
    sys.exit(f"Gate failed: tick-to-after-paint p95 above {limit:.2f} ms.")
if not rss or int(rss.group(1)) > 768 * 1024:
    sys.exit("Gate failed: app peak RSS exceeded 768 MiB or was unavailable.")
PY
