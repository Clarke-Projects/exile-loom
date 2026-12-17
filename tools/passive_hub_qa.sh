#!/usr/bin/env bash
# Exact staged build, real pointer, isolated bundled plan. No user DB access.
set -euo pipefail
ulimit -c 0
out="${1:?}"; launcher="${2:?}"
mkdir -p "$out"/{config,data,cache,state}
"${XVFB:-Xvfb}" -displayfd 3 -screen 0 1700x950x24 -nolisten tcp 3>"$out/display" >"$out/server.log" 2>&1 & xv=$!
trap 'kill "$xv" "${app:-}" "${wm:-}" 2>/dev/null || true' EXIT
for i in {1..70}; do test -s "$out/display" && break; sleep .1; done
export DISPLAY=":$(cat "$out/display")" GDK_BACKEND=x11 GTK_THEME=Breeze-Dark GTK_A11Y=none GIO_USE_VFS=local
export XDG_CONFIG_HOME="$out/config" XDG_DATA_HOME="$out/data" XDG_CACHE_HOME="$out/cache" XDG_STATE_HOME="$out/state"
cfg=()
[[ -z "${OPENBOX_CONFIG:-}" ]] || cfg=(--config-file "$OPENBOX_CONFIG")
env LD_LIBRARY_PATH="${OPENBOX_LIBDIR:-}" "${OPENBOX:-openbox}" "${cfg[@]}" >"$out/wm.log" 2>&1 & wm=$!
for i in {1..50}; do xprop -root _NET_SUPPORTING_WM_CHECK | grep -q 'window id #' && break; sleep .12; done
G_DEBUG=fatal-warnings GSK_RENDERER=cairo "$launcher" --page=tree >"$out/app.log" 2>&1 & app=$!
for i in {1..100}; do
  id=$(xdotool search --onlyvisible --name 'Exile Loom.*PoE2 Planner' 2>/dev/null | tail -1 || true)
  test -n "$id" && break
  kill -0 "$app"; sleep .1
done
test -n "$id"
# Do not XResizeWindow while GTK/X11 is still submitting the first frame.
sleep 1.3
xdotool windowmove "$id" 0 0
sleep .35
xdotool windowsize "$id" 1700 950
sleep 1.5
# Resizing the top level need not reset its camera. Explicitly fit the hub
# at the measured 1700×950 allocation (body x22..1428, y339..907).
xdotool mousemove --window "$id" 176 267 click 1
sleep .6
import -window "$id" "$out/native-hub.png"
db="$out/data/demon-magus/builds-v1.sqlite"
before="$(sqlite3 -readonly "$db" 'select count(*) from route_drafts; select count(*) from campaign_ledgers;')"
# First reward of batch two, Head of the Winter Wolf, offset +80,-206 at 139%.
xdotool mousemove --window "$id" 805 418
sleep 1.2
import -window root "$out/native-reward-hover.png"
# The in-canvas card is beside the selected socket (not just its outline).
for image in native-hub native-reward-hover; do
  magick "$out/$image.png" -crop 205x180+833+350 +repage -depth 8 RGB:"$out/$image.rgb"
done
python3 - "$out/native-hub.rgb" "$out/native-reward-hover.rgb" <<'ASSERT'
from pathlib import Path
import sys
a, b = [Path(p).read_bytes() for p in sys.argv[1:]]
assert len(a) == len(b) == 205*180*3
assert sum(abs(x-y)>45 for x,y in zip(a,b)) > 250, "reward card did not render"
ASSERT
rm "$out/native-hub.rgb" "$out/native-reward-hover.rgb"
if command -v tesseract >/dev/null && tesseract --list-langs 2>/dev/null | grep -qx eng; then
  tesseract "$out/native-reward-hover.png" stdout 2>/dev/null >"$out/native-hover.txt"
  grep -qi 'Head of the Winter Wolf' "$out/native-hover.txt"
  grep -qi '10% to Cold Resistance' "$out/native-hover.txt"
fi
xdotool click 1
dialog=''
for i in {1..20}; do
  dialog=$(xdotool search --onlyvisible --name '^Campaign reward socket$' 2>/dev/null | tail -1 || true)
  test -n "$dialog" && break
  sleep .15
done
test -n "$dialog"
sleep .55
import -window "$dialog" "$out/native-socket.png"
if command -v tesseract >/dev/null && tesseract --list-langs 2>/dev/null | grep -qx eng; then
  tesseract "$out/native-socket.png" stdout 2>/dev/null | grep -qi 'Head of the Winter Wolf'
fi
after="$(sqlite3 -readonly "$db" 'select count(*) from route_drafts; select count(*) from campaign_ledgers;')"
test "$before" = "$after"
echo 'Packaged hub: actual socket click opened its dialog without spending or claiming.'
