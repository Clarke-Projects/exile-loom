#!/usr/bin/env bash
set -euo pipefail
# Extended regression suite: each ignored test in the explicit registry runs
# in its own process and disposable state, under a private Wayland compositor.
out="${1:?pass an output directory}"
mkdir -p "$out"; out="$(cd "$out" && pwd)"
cd "$(dirname "$0")/.."
revision="$(git rev-parse HEAD)"
printf '%s\n' "$revision" > "$out/revision"
export CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo build --locked --offline -p desktop -p demon-planner-mcp >"$out/build.log" 2>&1
cargo test --locked --offline -p desktop -- --list --ignored > "$out/compiled-ignored.txt" 2>"$out/list-build.log"
python3 tools/check_native_qa_registry.py --compiler-listing "$out/compiled-ignored.txt" > "$out/registry.log"
cp tools/qa/wayland_extended_cases.txt "$out/cases.txt"
: > "$out/results.log"
T=$(mktemp -d)
cleanup() {
 for _ in {1..30}; do mountpoint -q "$T/run/doc" || break; sleep .1; done
 if mountpoint -q "$T/run/doc"; then fusermount3 -u "$T/run/doc" || return; fi
 rm -rf --one-file-system -- "$T"
}
trap cleanup EXIT
mkdir -m 700 "$T/run"
mkdir "$T/config" "$T/data" "$T/cache" "$T/state"
export XDG_RUNTIME_DIR="$T/run" XDG_CONFIG_HOME="$T/config" XDG_DATA_HOME="$T/data" XDG_CACHE_HOME="$T/cache" XDG_STATE_HOME="$T/state"
export XDG_SESSION_TYPE=wayland WAYLAND_DISPLAY="" DISPLAY="" GTK_A11Y=none GIO_USE_VFS=local GTK_THEME=Breeze-Dark XDG_CURRENT_DESKTOP=KDE
ulimit -c 0
mkdir -p "$T/config/xdg-desktop-portal"
printf '[preferred]\ndefault=kde;gtk\norg.freedesktop.impl.portal.Settings=gtk\n' > "$T/config/xdg-desktop-portal/portals.conf"
dbus-run-session -- bash -c '
kwin_wayland --virtual --width 1280 --height 800 --socket plannerqa --no-lockscreen --no-global-shortcuts >"$1/compositor.log" 2>&1 &
K=$!
trap "kill $K 2>/dev/null || true; wait $K 2>/dev/null || true" EXIT
for i in {1..100}; do test -S "$XDG_RUNTIME_DIR/plannerqa" && break; sleep .1; done
test -S "$XDG_RUNTIME_DIR/plannerqa"
export WAYLAND_DISPLAY=plannerqa GDK_BACKEND=wayland QT_QPA_PLATFORM=wayland GDK_DISABLE=vulkan G_DEBUG=fatal-warnings
dbus-update-activation-environment WAYLAND_DISPLAY DISPLAY GDK_BACKEND QT_QPA_PLATFORM XDG_RUNTIME_DIR XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME XDG_STATE_HOME XDG_CURRENT_DESKTOP XDG_SESSION_TYPE
fail=0
while IFS= read -r name; do
  case_root=$(mktemp -d "$XDG_RUNTIME_DIR/extended-case.XXXXXX")
  mkdir -p "$case_root"/{data,config,cache,state}
  rc=0
  # The full profile and all-slot workflows exercise many native pages;
  # use a bounded, separately justified budget without relaxing assertions.
  budget=150
  case "$name" in
    native_fresh_overview_all_gear_slots_and_both_weapon_sets|native_full_session_profile_switching_isolated) budget=720 ;;
  esac
  env XDG_DATA_HOME="$case_root/data" XDG_CONFIG_HOME="$case_root/config" XDG_CACHE_HOME="$case_root/cache" XDG_STATE_HOME="$case_root/state" timeout "$budget" cargo test --locked --offline -p desktop "$name" -- --ignored --test-threads=1 --nocapture > "$1/$name.log" 2>&1 || rc=$?
  if [[ "$rc" = 0 ]] && grep -q "1 passed; 0 failed" "$1/$name.log"; then
    printf "PASS %s\n" "$name" >> "$1/results.log"
  else
    printf "FAIL %s (%s)\n" "$name" "$rc" >> "$1/results.log"; fail=$((fail+1))
  fi
done < "$1/cases.txt"
printf "FAIL_COUNT=%s\n" "$fail" >> "$1/results.log"
exit "$((fail != 0))"
' _ "$out"
test "$(git rev-parse HEAD)" = "$revision"
printf '%s\n' "$revision" > "$out/complete"
