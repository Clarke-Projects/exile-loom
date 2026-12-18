#!/usr/bin/env bash
# Optional real input check; only targets a disposable virtual compositor.
set -euo pipefail
[[ $# == 3 ]] || { echo "usage: $0 desktop-test-elf verified-app-bundle evidence-dir" >&2; exit 2; }
binary="$(realpath -e "$1")"
bundle="$(realpath -e "$2")"
out="$(realpath -m "$3")"
[[ -x "$binary" && -f "$bundle/SHA256SUMS" ]] || exit 2
mkdir -p "$out"
(cd "$bundle" && sha256sum --quiet --strict -c SHA256SUMS)
root="$(cd "$(dirname "$0")" && pwd)"
private="$(mktemp -d /tmp/excanvas.XXXXXX)"
trap 'if ! mountpoint -q "$private/run/doc"; then rm -rf --one-file-system -- "$private"; fi' EXIT
mkdir -m 700 "$private/run" "$private/config" "$private/data" "$private/cache" "$private/state"
export XDG_RUNTIME_DIR="$private/run" XDG_CONFIG_HOME="$private/config" XDG_DATA_HOME="$private/data"
export XDG_CACHE_HOME="$private/cache" XDG_STATE_HOME="$private/state"
unset WAYLAND_SOCKET GSK_RENDERER
export XDG_SESSION_TYPE=wayland WAYLAND_DISPLAY="" DISPLAY="" GTK_A11Y=none GIO_USE_VFS=local
export GTK_THEME=Breeze-Dark XDG_CURRENT_DESKTOP=KDE XKB_DEFAULT_LAYOUT=us
export EXILE_CANVAS_QA_INPUT="$private/wayland-input" EXILE_ISOLATED_CANVAS_QA=yes
export DEMON_DATA_DIR="$bundle/share/demon-magus/data/poe2-1.0.0.4-native-seed-v1"
export DEMON_ASSET_DIR="$bundle/share/demon-magus/assets/preview"
export DEMON_CATALOG_ART_DIR="$bundle/share/demon-magus/assets/catalog-art"
pkg-config --modversion KWaylandClient Qt6Core Qt6Gui wayland-client >"$out/input-dependencies.txt"
read -r -a flags <<<"$(pkg-config --cflags --libs KWaylandClient Qt6Core Qt6Gui wayland-client)"
g++ -std=c++20 "$root/native_canvas_input.cpp" -o "$EXILE_CANVAS_QA_INPUT" "${flags[@]}"
sha256sum "$binary" "$root/native_canvas_input.cpp" "$EXILE_CANVAS_QA_INPUT" "$bundle/SOURCE-COMMIT" >"$out/input-sha256.txt"
mkdir "$XDG_CONFIG_HOME/xdg-desktop-portal"
printf '[preferred]\ndefault=kde;gtk\norg.freedesktop.impl.portal.Settings=gtk\n' >"$XDG_CONFIG_HOME/xdg-desktop-portal/portals.conf"
ulimit -c 0
dbus-run-session -- bash -euc '
  kwin_wayland --virtual --width 1600 --height 1000 --socket excanvas --no-lockscreen --no-global-shortcuts >"$2/compositor.log" 2>&1 &
  K=$!
  trap "kill \"\$K\" 2>/dev/null || true; wait \"\$K\" 2>/dev/null || true" EXIT
  for _ in {1..120}; do test -S "$XDG_RUNTIME_DIR/excanvas" && break; sleep .1; done
  test -S "$XDG_RUNTIME_DIR/excanvas"
  export WAYLAND_DISPLAY=excanvas GDK_BACKEND=wayland QT_QPA_PLATFORM=wayland
  dbus-update-activation-environment WAYLAND_DISPLAY DISPLAY GDK_BACKEND QT_QPA_PLATFORM XDG_RUNTIME_DIR XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME XDG_STATE_HOME XDG_CURRENT_DESKTOP XDG_SESSION_TYPE
  export G_DEBUG=fatal-warnings GDK_DISABLE=vulkan XKB_DEFAULT_LAYOUT=us
  test=native_passive_canvas_keyboard_pan_zoom_and_search_leave_build_unchanged
  timeout 110 "$1" "$test" --ignored --test-threads=1 --nocapture >"$2/$test.log" 2>&1 || { cat "$2/$test.log"; exit 1; }
  grep -F "1 passed; 0 failed" "$2/$test.log"
' _ "$binary" "$out" >"$out/native-session.log" 2>&1
cat "$out/native-session.log"
