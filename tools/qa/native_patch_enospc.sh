#!/usr/bin/env bash
# Explicit Linux QA only. Does not allocate a full disk or use an owner profile.
set -euo pipefail

test_binary="$(realpath -- "${1:?Usage: native_patch_enospc.sh COMPILED_DESKTOP_TEST_BINARY NEW_EVIDENCE_DIRECTORY}")"
evidence="$(realpath -m -- "${2:?Give a new evidence directory}")"
test -x "$test_binary"
mkdir -- "$evidence"
root="$(mktemp -d)"
trap 'rm -rf -- "$root"' EXIT
here="$(cd "$(dirname "$0")" && pwd)"
final_id='poe2-1.0.0.4-supported-1.0.0c-v3'
marker='EXILE_QA: injected ENOSPC at the verified v3 publish rename'
cc -shared -fPIC -Wall -Wextra -Werror "$here/patch_rename_enospc.c" -ldl -o "$root/fault.so"
mkdir -p "$root"/{config,cache,data,state,runtime}
chmod 700 "$root/runtime"
export XDG_CONFIG_HOME="$root/config" XDG_CACHE_HOME="$root/cache"
export XDG_DATA_HOME="$root/data" XDG_STATE_HOME="$root/state" XDG_RUNTIME_DIR="$root/runtime"
export XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=KDE WAYLAND_DISPLAY="" DISPLAY=""
export GTK_A11Y=none GTK_THEME=Adwaita:dark GSK_RENDERER=cairo
export GIO_USE_VFS=local
export DEMON_PATCH_ENOSPC_QA_TARGET="$XDG_DATA_HOME/demon-magus/active-game-data/$final_id"
sha256sum "$test_binary" > "$evidence/TEST-ELF-SHA256"
ulimit -c 0
dbus-run-session -- bash -c '
    set -euo pipefail
    root="$1"; evidence="$2"; test_binary="$3"; marker="$4"
    kwin_wayland --virtual --width 1280 --height 800 --socket plannerqa         --no-lockscreen --no-global-shortcuts >"$evidence/compositor.log" 2>&1 &
    compositor=$!
    trap "kill \"$compositor\" 2>/dev/null || true; wait \"$compositor\" 2>/dev/null || true" EXIT
    for _ in {1..100}; do test -S "$XDG_RUNTIME_DIR/plannerqa" && break; sleep .1; done
    test -S "$XDG_RUNTIME_DIR/plannerqa"
    export WAYLAND_DISPLAY=plannerqa GDK_BACKEND=wayland QT_QPA_PLATFORM=wayland G_DEBUG=fatal-warnings
    dbus-update-activation-environment WAYLAND_DISPLAY GDK_BACKEND QT_QPA_PLATFORM         XDG_RUNTIME_DIR XDG_CONFIG_HOME XDG_DATA_HOME XDG_CACHE_HOME XDG_STATE_HOME         XDG_CURRENT_DESKTOP XDG_SESSION_TYPE
    qa_args=(native_patch_update_is_inline_and_installs_active_catalog --ignored --nocapture --test-threads=1)
    final="$DEMON_PATCH_ENOSPC_QA_TARGET"
    parent="$(dirname "$final")"
    code=0
    LD_PRELOAD="$root/fault.so" EXILE_PATCH_FAULT_TARGET="$final"         "$test_binary" "${qa_args[@]}" >"$evidence/injected.log" 2>&1 || code=$?
    # The existing acceptance fixture expects success, so precisely its
    # waiting assertion fails after the injected publish error. A crash or
    # unrelated early failure is not accepted as a successful fault test.
    test "$code" = 101
    grep -Fq "assertion failed: std::time::Instant::now() < deadline" "$evidence/injected.log"
    test "$(grep -Fc "$marker" "$evidence/injected.log")" = 1
    test ! -e "$final"
    test -d "$parent"
    test -z "$(find "$parent" -mindepth 1 -maxdepth 1 -print -quit)"
    printf "%s\n" "Verified commit-path ENOSPC reached; successor absent, transient stage cleaned."         >"$evidence/RECEIPT"
    # The fixture requires a new archive. Retain the failed run archive as
    # evidence inside this disposable root, not in the distributed package.
    archive_dir="$XDG_DATA_HOME/demon-magus"
    mkdir "$root/archive-before-retry"
    for artifact in "$archive_dir"/patch-archive-v1.sqlite*; do
        test -e "$artifact" || continue
        mv -- "$artifact" "$root/archive-before-retry/"
    done
    "$test_binary" "${qa_args[@]}" >"$evidence/retry.log" 2>&1
    test -f "$final/manifest.json"
    test -z "$(find "$parent" -mindepth 1 -maxdepth 1 -name ".*.staging" -print -quit)"
    grep -Fq "1 passed; 0 failed" "$evidence/retry.log"
    printf "%s\n" "Uninjected retry activated exact v3 and reran all positive/negative fixture checks."         >>"$evidence/RECEIPT"
    (cd "$final"; sha256sum ./*.sqlite ./manifest.json ./PATCH-PROVENANCE.json) >"$evidence/ACTIVE-FILES-SHA256"
    mkdir "$evidence/test-only-activated"
    cp -a -- "$final" "$evidence/test-only-activated/"
' _ "$root" "$evidence" "$test_binary" "$marker"
cat "$evidence/RECEIPT"
