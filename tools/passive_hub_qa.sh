#!/usr/bin/env bash
# Exact staged build, real pointer, isolated bundled plan. No user DB access.
set -euo pipefail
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
xdotool windowsize "$id" 1700 950
xdotool windowmove "$id" 0 0
sleep 1.8
# Resizing the top level need not reset its camera. Explicitly fit the hub
# at the measured 1700×950 allocation (body x22..1428, y339..907).
xdotool mousemove --window "$id" 1487 881 click 1
sleep .6
import -window "$id" "$out/native-hub.png"
db="$out/data/demon-magus/builds-v1.sqlite"
before="$(sqlite3 -readonly "$db" 'select count(*) from route_drafts; select count(*) from campaign_ledgers;')"
# First confirmed reward, Gemrot Skull, offset +80,+202 at 139%.
xdotool mousemove --window "$id" 805 825
sleep 1.2
import -window root "$out/native-reward-hover.png"
# The area beneath the selected socket (not its hover outline) must change.
hover_pixels() {
  magick "$1" -crop 145x80+735+849 +repage -depth 8 RGB:- |
    python3 -c 'import sys; p=sys.stdin.buffer.read(); print(sum(r>170 and g>150 and b>110 for r,g,b in zip(p[::3],p[1::3],p[2::3])))'
}
test "$(hover_pixels "$out/native-reward-hover.png")" -gt "$(( $(hover_pixels "$out/native-hub.png") + 50 ))"
if command -v tesseract >/dev/null && tesseract --list-langs 2>/dev/null | grep -qx eng; then
  tesseract "$out/native-reward-hover.png" stdout 2>/dev/null >"$out/native-hover.txt"
  grep -qi 'Gemrot Skull' "$out/native-hover.txt"
  grep -qi '30 to Spirit' "$out/native-hover.txt"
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
  tesseract "$out/native-socket.png" stdout 2>/dev/null | grep -qi 'Gemrot Skull'
fi
after="$(sqlite3 -readonly "$db" 'select count(*) from route_drafts; select count(*) from campaign_ledgers;')"
test "$before" = "$after"
echo 'Packaged hub: actual socket click opened its dialog without spending or claiming.'
