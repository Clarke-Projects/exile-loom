#!/usr/bin/env bash
# Short isolated capture of the tree page on the live :0 display.
# Uses temp XDG dirs so the real profiles are untouched; captures only the
# app window, then kills the app.
set -u
cd "$(dirname "$0")/.."
tmp=$(mktemp -d /tmp/treeqa.XXXXXX)
echo "TMP=$tmp"
export DISPLAY=:0 GDK_BACKEND=x11 GSK_RENDERER=cairo
export XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" GTK_A11Y=none
"${CARGO_TARGET_DIR:-target}/debug/desktop" --page=tree >"$tmp/tree.log" 2>&1 &
app=$!
win=""
for i in $(seq 1 60); do
  win=$(xdotool search --onlyvisible --name 'Demon Magus' 2>/dev/null | tail -1 || true)
  [ -n "$win" ] && break
  sleep 0.5
done
echo "WIN=$win"
if [ -z "$win" ]; then
  echo "NO WINDOW"; cat "$tmp/tree.log" | head -20
  kill "$app" 2>/dev/null
  exit 1
fi
mkdir -p /tmp/treeqa-shots
sleep 1
xdotool getwindowgeometry "$win"
import -window "$win" /tmp/treeqa-shots/tree-default.png && echo "CAPTURED tree-default.png"
# Zoom in toward the portrait: scroll up over the canvas centre, then capture.
W=$(xdotool getwindowgeometry "$win" | awk '/Geometry/ {split($2,a,","); print a[1]}')
H=$(xdotool getwindowgeometry "$win" | awk '/Geometry/ {split($2,a,","); print a[2]; }' | cut -d' ' -f1)
xdotool windowfocus --sync "$win"
xdotool mousemove --window "$win" $((W/2)) $((H/2))
for i in 1 2 3 4 5 6 7 8; do xdotool click 4; sleep 0.15; done
sleep 0.6
import -window "$win" /tmp/treeqa-shots/tree-zoomed.png && echo "CAPTURED tree-zoomed.png"
# Capture again after clicking the centre (class start) button if present: try
# keyboard Ctrl+Z is not it; just also grab the overview page inline tree.
kill "$app" 2>/dev/null
wait "$app" 2>/dev/null
echo "LOG-TAIL:"; tail -5 "$tmp/tree.log"