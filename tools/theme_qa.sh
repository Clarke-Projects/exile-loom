#!/usr/bin/env bash
# Spawn a private X display, never touch the user's desktop or global GTK theme.
set -euo pipefail
out="${1:?pass an output directory}"
mkdir -p "$out"; out="$(cd "$out" && pwd)"
cd "$(dirname "$0")/.."
cargo build --offline -p desktop
tmp="$(mktemp -d)"
"${XVFB:-Xvfb}" -displayfd 3 -screen 0 1280x900x24 -nolisten tcp 3>"$tmp/display" >"$tmp/xvfb.log" 2>&1 & xv=$!
trap 'kill "$xv" 2>/dev/null || true' EXIT
for i in {1..70}; do test -s "$tmp/display" && break; sleep .1; done
test -s "$tmp/display" || { cat "$tmp/xvfb.log"; exit 1; }
export DISPLAY=":$(cat "$tmp/display")" GDK_BACKEND=x11 GSK_RENDERER=cairo XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" GTK_A11Y=none GIO_USE_VFS=local
for theme in Breeze Breeze-Dark Adwaita Adwaita-dark; do
 GTK_THEME="$theme" timeout 18 "${CARGO_TARGET_DIR:-target}/debug/desktop" --smoke >"$out/$theme.log" 2>&1
 grep -q 'all ten pages' "$out/$theme.log"
 if grep -Ei 'GtkGizmo.*slider.*reported min|Theme parser|Gtk-CRITICAL' "$out/$theme.log"; then exit 1; fi
 printf '%s: ten pages, no slider size warning or GTK critical\n' "$theme"
done
