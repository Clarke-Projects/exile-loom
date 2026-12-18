#!/usr/bin/env bash
# Compare like-for-like release ELFs (each with EXILE_LOOM_TIMING=1 support).
# App after-paint timestamps are not compositor presentation or scanout.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
out="$(realpath -m "${1:?usage: startup_timing_qa.sh OUT BASELINE_ELF [CANDIDATE_ELF]}")"
before="$(realpath "${2:?baseline ELF required}")"
after="${3:-}"
if [[ -n "$after" ]]; then after="$(realpath "$after")"; fi
runs="${EXILE_TIMING_REPEATS:-5}"
mkdir -p "$out"
printf 'baseline %s\n' "$(sha256sum "$before")" >"$out/binaries.txt"
if [[ -n "$after" ]]; then printf 'candidate %s\n' "$(sha256sum "$after")" >>"$out/binaries.txt"; fi
command -v kwin_wayland >/dev/null
command -v dbus-run-session >/dev/null
T="$(mktemp -d)"
cleanup() {
  local rc=$? doc="$T/run/doc"
  trap - EXIT
  for _ in {1..30}; do mountpoint -q -- "$doc" || break; sleep .1; done
  if mountpoint -q -- "$doc" && ! fusermount3 -u -- "$doc"; then
    echo "Private QA document mount is still present: $doc" >&2
    exit 1
  fi
  rm -rf --one-file-system -- "$T"
  exit "$rc"
}
trap cleanup EXIT
mkdir -m 700 "$T/run"
mkdir "$T/config" "$T/data" "$T/cache" "$T/state"
export XDG_RUNTIME_DIR="$T/run" XDG_CONFIG_HOME="$T/config" XDG_DATA_HOME="$T/data" XDG_CACHE_HOME="$T/cache" XDG_STATE_HOME="$T/state"
export XDG_SESSION_TYPE=wayland WAYLAND_DISPLAY="" DISPLAY="" GTK_A11Y=none GIO_USE_VFS=local
export GTK_THEME="${EXILE_TIMING_THEME:-Breeze-Dark}" XDG_CURRENT_DESKTOP=KDE
export DEMON_DATA_DIR="${DEMON_DATA_DIR:-$root/data/poe2-1.0.0.4-native-seed-v1}"
export DEMON_ASSET_DIR="${DEMON_ASSET_DIR:-$root/assets/preview}"
export DEMON_CATALOG_ART_DIR="${DEMON_CATALOG_ART_DIR:-$root/assets/catalog-art}"
unset GSK_RENDERER GDK_DISABLE LIBGL_ALWAYS_SOFTWARE
mkdir -p "$T/config/xdg-desktop-portal"
printf '[preferred]\ndefault=kde;gtk\norg.freedesktop.impl.portal.Settings=gtk\n' >"$T/config/xdg-desktop-portal/portals.conf"
ulimit -c 0
dbus-run-session -- bash -euc '
  kwin_wayland --virtual --width 1920 --height 1080 --socket exile-timing-qa --no-lockscreen --no-global-shortcuts >"$1/compositor.log" 2>&1 &
  K=$!
  trap '"'"'kill "$K" 2>/dev/null || true; wait "$K" 2>/dev/null || true'"'"' EXIT
  for _ in {1..100}; do test -S "$XDG_RUNTIME_DIR/exile-timing-qa" && break; sleep .1; done
  test -S "$XDG_RUNTIME_DIR/exile-timing-qa"
  export WAYLAND_DISPLAY=exile-timing-qa GDK_BACKEND=wayland QT_QPA_PLATFORM=wayland
  dbus-update-activation-environment WAYLAND_DISPLAY DISPLAY GDK_BACKEND QT_QPA_PLATFORM XDG_RUNTIME_DIR XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME XDG_STATE_HOME XDG_CURRENT_DESKTOP XDG_SESSION_TYPE
  python3 "$2/tools/startup_timing_qa.py" "$1" "$3" "$4" "$5"
' _ "$out" "$root" "$before" "$after" "$runs" >"$out/session.log" 2>&1 || { cat "$out/session.log" >&2; exit 1; }
cat "$out/results.json"
