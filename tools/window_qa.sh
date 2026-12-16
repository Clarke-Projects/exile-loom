#!/usr/bin/env bash
# Drive the actual title-bar buttons against a private X11 window manager.
set -euo pipefail
out="${1:?pass an output directory}"
mkdir -p "$out"; out="$(cd "$out" && pwd)"
cd "$(dirname "$0")/.."
cargo build --offline -p desktop
tmp="$(mktemp -d)"
"${XVFB:-Xvfb}" -displayfd 3 -screen 0 1280x900x24 -nolisten tcp 3>"$tmp/display" >"$tmp/xvfb.log" 2>&1 & xv=$!
trap 'kill "$xv" "${app:-}" "${wm:-}" 2>/dev/null || true' EXIT
for i in {1..70}; do test -s "$tmp/display" && break; sleep .1; done
test -s "$tmp/display"
export DISPLAY=":$(cat "$tmp/display")" GDK_BACKEND=x11 GSK_RENDERER=cairo XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" GTK_A11Y=none GIO_USE_VFS=local
if [ -n "${OPENBOX_CONFIG:-}" ]; then cfg=(--config-file "$OPENBOX_CONFIG"); else cfg=(); fi
env LD_LIBRARY_PATH="${OPENBOX_LIBDIR:-}" "${OPENBOX:-openbox}" "${cfg[@]}" >"$tmp/wm.log" 2>&1 & wm=$!
for i in {1..50}; do xprop -root _NET_SUPPORTING_WM_CHECK | grep -q 'window id #' && break; sleep .1; done
xprop -root _NET_SUPPORTING_WM_CHECK | grep -q 'window id #' || { cat "$tmp/wm.log"; exit 1; }
"${CARGO_TARGET_DIR:-target}/debug/desktop" >"$tmp/gtk.log" 2>&1 & app=$!
for i in {1..70}; do win="$(xdotool search --onlyvisible --name 'Demon Magus' 2>/dev/null | tail -1 || true)"; test -n "$win" && break; sleep .1; done
test -n "$win"
sleep .5
capture(){ import -window "$win" "$out/$1.png"; }
click_right(){
 local width
 width="$(xdotool getwindowgeometry --shell "$win" | sed -n 's/^WIDTH=//p')"
 xdotool mousemove --window "$win" "$((width - $1))" 30 click 1
 sleep .4
}
capture builds
if [ "${BUILD_FLOW_QA:-0}" = 1 ]; then
 xdotool mousemove --window "$win" 79 327 click 1
 for i in {1..40}; do dialog="$(xdotool search --onlyvisible --name '^New build$' 2>/dev/null | tail -1 || true)"; test -n "$dialog" && break; sleep .1; done
 test -n "$dialog"
 xdotool windowactivate --sync "$dialog"; xdotool type 'Empty Workspace QA'
 xdotool key Return
 sleep .55
 db="$XDG_DATA_HOME/demon-magus/builds-v1.sqlite"
 sqlite3 "$db" 'select name,class,snapshot from builds where archived=0' | grep -Fx 'Empty Workspace QA|Witch|0'
 capture empty-build
 xdotool mousemove --window "$win" 136 81 click 1
 sleep .25
 xdotool mousemove --window "$win" 220 327 click 1
 for i in {1..40}; do dialog="$(xdotool search --onlyvisible --name '^Duplicate build$' 2>/dev/null | tail -1 || true)"; test -n "$dialog" && break; sleep .1; done
 test -n "$dialog"
 xdotool windowactivate --sync "$dialog"; xdotool key ctrl+a; xdotool type 'Demon Magus QA copy'; xdotool key Return
 sleep .55
 sqlite3 "$db" "select name,json_array_length(payload->'items') from builds where id=(select active from preferences)" | grep -Fx 'Demon Magus QA copy|15'
 capture copied-build
fi
click_right 93
xprop -id "$win" _NET_WM_STATE | grep -q '_NET_WM_STATE_MAXIMIZED_VERT'
capture maximized
click_right 93
if xprop -id "$win" _NET_WM_STATE | grep -q '_NET_WM_STATE_MAXIMIZED_VERT'; then echo 'Restore failed'; exit 1; fi
click_right 150
xprop -id "$win" _NET_WM_STATE | grep -q '_NET_WM_STATE_HIDDEN'
xdotool windowactivate --sync "$win"
sleep .35
if xprop -id "$win" _NET_WM_STATE | grep -q '_NET_WM_STATE_HIDDEN'; then echo 'Activation failed'; exit 1; fi
click_right 36
wait "$app"
echo 'Actual title-bar clicks passed: maximize, restore, minimize, activate and close.'
