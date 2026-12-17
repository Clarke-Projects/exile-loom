#!/usr/bin/env bash
set -euo pipefail
# Exercise the packaged GTK canvas in a disposable profile.
ulimit -c 0
out="${1:?}"
launcher="${2:?}"
mkdir -p "$out"/{config,data,cache,state}
"${XVFB:-Xvfb}" -displayfd 3 -screen 0 1280x900x24 -nolisten tcp 3>"$out/display" >"$out/server.log" 2>&1 & xv=$!
trap 'kill "$xv" "${app:-}" "${wm:-}" 2>/dev/null || true' EXIT
for i in {1..70}; do test -s "$out/display" && break; sleep .1; done
export DISPLAY=":$(cat "$out/display")" GDK_BACKEND=x11 GTK_THEME=Breeze-Dark GTK_A11Y=none GIO_USE_VFS=local
export XDG_CONFIG_HOME="$out/config" XDG_DATA_HOME="$out/data" XDG_CACHE_HOME="$out/cache" XDG_STATE_HOME="$out/state"
cfg=()
[[ -z "${OPENBOX_CONFIG:-}" ]] || cfg=(--config-file "$OPENBOX_CONFIG")
env LD_LIBRARY_PATH="${OPENBOX_LIBDIR:-}" "${OPENBOX:-openbox}" "${cfg[@]}" >"$out/wm.log" 2>&1 & wm=$!
for i in {1..50}; do xprop -root _NET_SUPPORTING_WM_CHECK | grep -q 'window id #' && break; sleep .12; done
env -u G_DEBUG -u GDK_DISABLE GSK_RENDERER=cairo "$launcher" --page=builds >"$out/app.log" 2>&1 & app=$!
for i in {1..100}; do
  id=$(xdotool search --onlyvisible --name 'Exile Loom.*PoE2 Planner' 2>/dev/null | tail -1 || true)
  test -n "$id" && break
  kill -0 "$app"; sleep .1
done
test -n "$id"; sleep 2.5
capture(){ import -window "$id" "$out/$1.png"; }
click(){ xdotool mousemove --window "$id" "$1" "$2" click 1; sleep "${3:-.7}"; kill -0 "$app"; }
capture "Builds"
click 63 328 .5
dialog=$(xdotool search --onlyvisible --name '^New build$' |tail -1)
import -window "$dialog" "$out/New-build-dialog.png"
xdotool type 'Tree QA: isolated replay'
xdotool key Return
sleep 2
xdotool windowfocus --sync "$id"
click 743 87 1.4
click 743 87 1.6
capture "Editable tree"
xdotool windowfocus --sync "$id"; sleep .7
click 848 391 .2
xdotool key ctrl+a
xdotool type 3
click 970 391 .6
capture "Budget set"
focus_node(){
 xdotool key ctrl+f
 sleep .2
 xdotool key ctrl+a
 xdotool type "$1"
 sleep .45
 xdotool key Return
 sleep .55
}
# Search centres its exact result. The native window can grow by one
# wrapped inspector row; read its current height rather than guessing Y.
centre_y() {
 local height
 height=$(xdotool getwindowgeometry --shell "$id" | sed -n 's/^HEIGHT=//p')
 printf '%s\n' "$((518 + (height - 740) / 2))"
}
node_click(){ click 389 "$(centre_y)" "${1:-.55}"; }
db="$out/data/demon-magus/builds-v1.sqlite"
assert_route(){
 sqlite3 -readonly "$db" 'select rev,payload from route_drafts order by build_id;' >"$out/$1.txt"
 python3 - "$out/$1.txt" "$2" "$3" <<'ASSERT'
from pathlib import Path
import json,sys
row=Path(sys.argv[1]).read_text().strip().split('|',1)
p=json.loads(row[1])
assert p['allocated']==sorted(filter(None,sys.argv[2].split(','))) and p['budget']==3,p
assert p['marks']==list(filter(None,sys.argv[3].split(','))),p
print(Path(sys.argv[1]).stem, p)
ASSERT
}
assert_route budget '' ''
focus_node '#18845'
node_click .45
assert_route nonadjacent '' ''
capture 'Unpreviewed route'
# The budget panel anchors above the scrollable inspector. Use the same
# public shortcut as the Find routes button rather than its scroll position.
xdotool key ctrl+shift+r
sleep .75
capture 'Previewed route'
assert_route preview '' ''
cmp "$out/nonadjacent.txt" "$out/preview.txt"
# Inspect the map, excluding its right inspector. Dashed route gold is
# brighter/more yellow than existing solid allocation edges and node artwork.
preview_pixels(){
 magick "$1" -crop 720x332+22+340 +repage -depth 8 RGB:- |
   python3 -c 'import sys; p=sys.stdin.buffer.read(); print(sum(r >= 247 and 209 <= g <= 230 and 70 <= b <= 122 for r,g,b in zip(p[::3],p[1::3],p[2::3])))'
}
unpreviewed=$(preview_pixels "$out/Unpreviewed route.png")
previewed=$(preview_pixels "$out/Previewed route.png")
test "$previewed" -gt "$((unpreviewed + 10))"
printf 'preview overlay gold pixels: %s → %s; saved route unchanged\n' "$unpreviewed" "$previewed"
focus_node '#4739'
xdotool mousemove --window "$id" 389 "$(centre_y)" keydown Shift click 1 keyup Shift
sleep .55; kill -0 "$app"
assert_route shift-mark '' 4739
focus_node '#4739'
capture 'Marked adjacent node'
node_click .55
capture "First point"
assert_route first 4739 4739
focus_node '#4739'
node_click .45
assert_route repeat 4739 4739
focus_node '#18845'
node_click .55
assert_route second 4739,18845 4739
focus_node '#1755'
node_click .55
assert_route third 4739,18845,1755 4739
capture "Three connected points"
focus_node '#55807'
node_click .55
assert_route over-budget 4739,18845,1755 4739
click 45 268 .55
assert_route undo 4739,18845 4739
click 106 268 .55
assert_route redo 4739,18845,1755 4739
xdotool key alt+F4
wait "$app" || true
mv "$out/app.log" "$out/first-app.log"
env -u G_DEBUG -u GDK_DISABLE GSK_RENDERER=cairo "$launcher" --page=tree >"$out/app.log" 2>&1 & app=$!
for i in {1..100}; do
  id=$(xdotool search --onlyvisible --name 'Exile Loom.*PoE2 Planner' 2>/dev/null | tail -1 || true)
  test -n "$id" && break
  kill -0 "$app"; sleep .1
done
test -n "$id"; sleep 3
click 743 87 .9
assert_route reopened 4739,18845,1755 4739
capture "Reopened tree"
click 841 533 .2
focus_node '#4739'
xdotool mousemove --window "$id" 389 "$(centre_y)" keydown Shift click 1 keyup Shift
sleep .55; kill -0 "$app"
assert_route reopened-mark-toggle 4739,18845,1755 '' 
! grep -Ei 'panicked at|Gtk-CRITICAL|Gdk-CRITICAL' "$out/"{first-app,app}.log
