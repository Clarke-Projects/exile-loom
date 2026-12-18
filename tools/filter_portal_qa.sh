#!/usr/bin/env bash
# Real GTK/XDG chooser round trip with fake Proton documents, never the game or desktop profile.
set -euo pipefail
out="${1:?pass an evidence output directory}"
mkdir -p "$out"; out="$(cd -- "$out" && pwd)"
cd "$(dirname -- "$0")/.."
tmp="$(mktemp -d)"
cleanup() {
    local rc=$? doc="$tmp/run/doc"
    trap - EXIT
    if [[ -n "${xv:-}" ]]; then kill "$xv" 2>/dev/null || true; wait "$xv" 2>/dev/null || true; fi
    for _ in {1..30}; do mountpoint -q -- "$doc" || break; sleep .1; done
    if mountpoint -q -- "$doc"; then fusermount3 -u -- "$doc" || exit 1; fi
    rm -rf --one-file-system -- "$tmp"
    exit "$rc"
}
trap cleanup EXIT
mkdir -m 700 "$tmp/run"
mkdir "$tmp/home" "$tmp/config" "$tmp/data" "$tmp/cache" "$tmp/state"
game="$tmp/Steam Library/steamapps/compatdata/2694490/pfx/drive_c/users/steamuser/Documents/My Games/Path of Exile 2"
mkdir -p "$game" "$tmp/config/xdg-desktop-portal" "$tmp/config/gtk-3.0"
touch "$tmp/config/gtk-3.0/bookmarks"
if [[ "${EXILE_FILTER_LARGE_FIXTURE:-0}" == 1 ]]; then
    # 475 twelve-line blocks = 5,700 lines. The deliberately missing exact
    # BaseType exercises real warning grouping, not a fixture-only lint stub.
    {
        printf '\357\273\277'
        for ((i = 1; i <= 475; i++)); do
            printf '%s\r\n' '# fixture' '# comment' '# comment' '# comment' '# comment' \
                '# comment' '# comment' '# comment' '# comment' '# comment' \
                'Show' '    BaseType == "__ExileLoom missing fixture base__"'
        done
    } >"$game/Source.filter"
else
    printf '\357\273\277# exact round trip\r\nHide\r\n    Rarity Normal\r\n' >"$game/Source.filter"
fi
printf '[preferred]\ndefault=gtk\norg.freedesktop.impl.portal.FileChooser=gtk\n' >"$tmp/config/xdg-desktop-portal/portals.conf"
"${XVFB:-Xvfb}" -displayfd 3 -screen 0 1280x800x24 -nolisten tcp 3>"$tmp/display" >"$out/xvfb.log" 2>&1 & xv=$!
for _ in {1..70}; do test -s "$tmp/display" && break; sleep .1; done
test -s "$tmp/display" || { cat "$out/xvfb.log"; exit 1; }
export DISPLAY=":$(cat "$tmp/display")" GDK_BACKEND=x11 GSK_RENDERER=cairo WAYLAND_DISPLAY=""
export XDG_RUNTIME_DIR="$tmp/run" XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data"
export XDG_CACHE_HOME="$tmp/cache" XDG_STATE_HOME="$tmp/state" XDG_SESSION_TYPE=x11
# Keep build tooling available, but even the chooser's initial home directory
# and user bookmarks must be disposable.
export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
export HOME="$tmp/home" XDG_CURRENT_DESKTOP=GNOME GDK_DEBUG=portals GTK_A11Y=none
export LC_ALL=C.UTF-8 GIO_USE_VFS=local
export EXILE_FILTER_PORTAL_FIXTURE="$game"
ulimit -c 0
dbus-run-session -- bash -c '
    set -euo pipefail
    dbus-update-activation-environment HOME DISPLAY GIO_USE_VFS WAYLAND_DISPLAY XDG_RUNTIME_DIR XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME XDG_STATE_HOME XDG_SESSION_TYPE XDG_CURRENT_DESKTOP
    match=$(printf "type=\x27method_call\x27,interface=\x27org.freedesktop.portal.FileChooser\x27")
    response=$(printf "type=\x27signal\x27,interface=\x27org.freedesktop.portal.Request\x27")
    dbus-monitor --session "$match" "$response" >"$1/portal.log" 2>&1 & monitor=$!
    test_pid=""
    cleanup_inner() { kill "$monitor" ${test_pid:+"$test_pid"} 2>/dev/null || true; }
    trap cleanup_inner EXIT
    timeout 110 cargo test --locked --offline -p desktop native_loot_filter_portal_roundtrip -- --ignored --nocapture >"$1/test.log" 2>&1 & test_pid=$!
    choose() {
        local wid
        wid="$(timeout 40 xdotool search --sync --onlyvisible --name "^$1\$" | head -n 1)"
        sleep .8
        xdotool windowfocus --sync "$wid"
        sleep .2
        xdotool key --clearmodifiers ctrl+l
        sleep .6
        xdotool key --clearmodifiers ctrl+a
        xdotool type --clearmodifiers --delay 10 "$2"
        sleep .5
        xdotool key --clearmodifiers Return
        for _ in {1..200}; do xdotool search --onlyvisible --name "^$1\$" | grep -Fxq "$wid" || return 0; sleep .05; done
        exit 1
    }
    choose "Open a local loot filter" "$EXILE_FILTER_PORTAL_FIXTURE/Source.filter"
    choose "Export a local filter copy" "$EXILE_FILTER_PORTAL_FIXTURE/Export.filter"
    choose "Open a local loot filter" "$EXILE_FILTER_PORTAL_FIXTURE/Export.filter"
    wait "$test_pid"; test_pid=""
' _ "$out" >"$out/private-session.log" 2>&1 || { cat "$out/test.log" "$out/private-session.log" "$out/portal.log"; exit 1; }
grep -q '1 passed' "$out/test.log"
test "$(grep -c 'member=OpenFile' "$out/portal.log")" -eq 2
test "$(grep -c 'member=SaveFile' "$out/portal.log")" -eq 1
awk '/member=Response/ { if ((getline) != 1 || $0 !~ /^   uint32 0$/) exit 1; n++ }
     END { if (n != 3) exit 1 }' "$out/portal.log"
cmp -- "$game/Source.filter" "$game/Export.filter"
sha256sum -- "$game/Source.filter" "$game/Export.filter" | sed "s@  $game/@  @" >"$out/filter-fixtures.sha256"
printf '%s\n' 'Portal fixture: two OpenFile requests, one SaveFile request, equal BOM/CRLF bytes, original unchanged.'
