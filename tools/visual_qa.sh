#!/usr/bin/env bash
# Native UI captures on a disposable X display, never the active desktop.
set -euo pipefail
out="${1:?pass an output directory}"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
cd "$(dirname "$0")/.."
cargo build --offline -p desktop
tmp="$(mktemp -d)"
"${XVFB:-Xvfb}" -displayfd 3 -screen 0 1280x900x24 -nolisten tcp 3>"$tmp/display" >"$tmp/xvfb.log" 2>&1 & xv=$!
trap 'kill "$xv" "${app:-}" 2>/dev/null || true' EXIT
for i in {1..70}; do test -s "$tmp/display" && break; sleep .1; done
test -s "$tmp/display" || { cat "$tmp/xvfb.log"; exit 1; }
export DISPLAY=":$(cat "$tmp/display")" GDK_BACKEND=x11 GSK_RENDERER=cairo XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" GTK_A11Y=none GIO_USE_VFS=local
for page in builds overview equipment gear-diff skills minions codex tree crafting loot-filters; do
 "${CARGO_TARGET_DIR:-target}/debug/desktop" --page="$page" >"$tmp/$page.log" 2>&1 & app=$!
 for i in {1..70}; do win="$(xdotool search --onlyvisible --name 'Demon Magus' 2>/dev/null | tail -1 || true)"; test -n "$win" && break; sleep .1; done
 test -n "$win" || { cat "$tmp/$page.log"; exit 1; }
 sleep .45
 import -window "$win" "$out/$page.png"
 if [ "$page" = overview ]; then xdotool windowsize "$win" 820 600; sleep .25; import -window "$win" "$out/overview-compact.png"; fi
 if [ "$page" = tree ]; then xdotool windowfocus --sync "$win"; xdotool mousemove --window "$win" 205 231 click 1; xdotool type 'Shattering'; xdotool key Return; sleep .35; import -window "$win" "$out/tree-search.png"; fi
 kill "$app"; wait "$app" || true
 if grep -Ei 'GtkGizmo.*slider.*reported min|Gtk-CRITICAL|Theme parser|application.*error' "$tmp/$page.log"; then exit 1; fi
done
"${CARGO_TARGET_DIR:-target}/debug/desktop" --smoke
