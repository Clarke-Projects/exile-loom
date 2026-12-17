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
# Keep GTK's system loader and theme data when QA uses a private prefix.
export XDG_DATA_DIRS="${XDG_DATA_DIRS:+$XDG_DATA_DIRS:}/usr/local/share:/usr/share"
export XDG_CONFIG_HOME="$out/config" XDG_DATA_HOME="$out/data" XDG_CACHE_HOME="$out/cache" XDG_STATE_HOME="$out/state"
cfg=()
[[ -z "${OPENBOX_CONFIG:-}" ]] || cfg=(--config-file "$OPENBOX_CONFIG")
env LD_LIBRARY_PATH="${OPENBOX_LIBDIR:-}" "${OPENBOX:-openbox}" "${cfg[@]}" >"$out/wm.log" 2>&1 & wm=$!
for i in {1..50}; do xprop -root _NET_SUPPORTING_WM_CHECK | grep -q 'window id #' && break; sleep .12; done
# GTK can report a duplicate submitted frame on synthetic Xvfb resize;
# retain fatal criticals and reject unexpected warnings after the replay.
G_DEBUG=fatal-criticals GSK_RENDERER=cairo "$launcher" --page=tree >"$out/app.log" 2>&1 & app=$!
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
db="$out/data/demon-magus/builds-v1.sqlite"
sqlite3 -readonly "$db" .dump > "$out/builds.before"
before="$(sqlite3 -readonly "$db" 'select count(*) from route_drafts; select count(*) from campaign_ledgers;')"
# Center hub in the current toolbar, not Reset this tree.
xdotool mousemove --window "$id" 545 267 click 1
sleep .8
# Pan the portrait beyond the top edge of the graph, as a user can do.
# Compare actual window pixels above the graph, not the canvas paintable:
# the app toolbar and navigation must be untouched while the canvas moves.
xdotool mousemove --window "$id" 1550 216
sleep .35
import -window "$id" "$out/hub-before-pan.png"
xdotool mousemove --window "$id" 700 560 mousedown 1
sleep .12
for y in 520 470 420 370 320 270 220 170; do
  xdotool mousemove --window "$id" 700 "$y"
  sleep .05
done
xdotool mouseup 1 mousemove --window "$id" 1550 216
sleep .55
import -window "$id" "$out/hub-panned-up.png"
for frame in hub-before-pan hub-panned-up; do
  magick "$out/$frame.png" -crop 1300x292+0+0 +repage -depth 8 "RGB:$out/$frame-toolbar.rgb"
  magick "$out/$frame.png" -crop 400x350+550+350 +repage -depth 8 "RGB:$out/$frame-map.rgb"
done
if cmp -s "$out/hub-before-pan-map.rgb" "$out/hub-panned-up-map.rgb"; then
  echo 'Viewport regression did not move the canvas.' >&2; exit 1
fi
if ! cmp -s "$out/hub-before-pan-toolbar.rgb" "$out/hub-panned-up-toolbar.rgb"; then
  echo 'Panning the hub changed pixels outside the canvas (toolbar and navigation).' >&2; exit 1
fi
rm -- "$out"/hub-{before-pan,panned-up}-{toolbar,map}.rgb
xdotool mousemove --window "$id" 545 267 click 1
sleep .8
import -window "$id" "$out/native-hub.png"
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
# Inspect the newly identified west-upper Gemcrust Skull socket too.
xdotool windowactivate --sync "$dialog" key alt+F4
for i in {1..20}; do
  if ! xdotool search --onlyvisible --name '^Campaign reward socket$' > /dev/null 2>&1; then break; fi
  sleep .15
done
if xdotool search --onlyvisible --name '^Campaign reward socket$' > /dev/null 2>&1; then
  echo 'Could not close the first viewer.' >&2; exit 1
fi
xdotool windowactivate --sync "$id"
sleep .35
xdotool mousemove --window "$id" 504 602
sleep .6
import -window root "$out/gemcrust-hover.png"
xdotool click 1
dialog=''
for i in {1..20}; do
  dialog=$(xdotool search --onlyvisible --name '^Campaign reward socket$' 2>/dev/null | tail -1 || true)
  test -n "$dialog" && break
  sleep .15
done
test -n "$dialog"
sleep .55
import -window "$dialog" "$out/gemcrust-socket.png"
if command -v tesseract >/dev/null; then
  langs=$(tesseract --list-langs 2>/dev/null)
  lang=''
  if grep -qx eng <<<"$langs"; then lang=eng; elif grep -qx afr <<<"$langs"; then lang=afr; fi
  if [[ -n "$lang" ]]; then
    tesseract "$out/gemcrust-socket.png" stdout -l "$lang" 2>/dev/null > "$out/gemcrust.txt"
    grep -Eqi 'Gem[ce]rust Skull' "$out/gemcrust.txt"
    grep -Eqi '40 to Spirit' "$out/gemcrust.txt"
  fi
fi
after="$(sqlite3 -readonly "$db" 'select count(*) from route_drafts; select count(*) from campaign_ledgers;')"
test "$before" = "$after"
sqlite3 -readonly "$db" .dump > "$out/builds.after"
cmp "$out/builds.before" "$out/builds.after"
if grep -E '(Gtk|Gdk|GLib|GdkPixbuf)-(WARNING|CRITICAL)' "$out/app.log" |
    grep -v -F 'gdk_frame_timings_submitted() called on submitted frame.'; then
  echo 'Unexpected toolkit warning during the hub replay.' >&2
  exit 1
fi
echo 'Packaged hub: actual socket click opened its dialog without spending or claiming.'
