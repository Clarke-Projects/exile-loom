#!/usr/bin/env bash
# Time-bounded QA, with no writes to the live XDG profile or desktop session.
set -euo pipefail
out="${1:?pass an output directory}"
until_timestamp="${2:?pass a UTC finish timestamp in Unix seconds}"
case "$until_timestamp" in (*[!0-9]*|'') exit 2;; esac
mkdir -p "$out"; out="$(cd "$out" && pwd)"
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
"${XVFB:-Xvfb}" -displayfd 3 -screen 0 1280x900x24 -nolisten tcp 3>"$tmp/display" >"$tmp/xvfb.log" 2>&1 & xv=$!
trap 'kill "$xv" 2>/dev/null || true' EXIT
for i in {1..70}; do test -s "$tmp/display" && break; sleep .1; done
test -s "$tmp/display" || { cat "$tmp/xvfb.log"; exit 1; }
export DISPLAY=":$(cat "$tmp/display")" GDK_BACKEND=x11 GSK_RENDERER=cairo XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" GTK_A11Y=none GIO_USE_VFS=local
printf 'Started %s; target %s\n' "$(date -u -Is)" "$(date -u -d @"$until_timestamp" -Is)" >"$out/run.log"
i=0; failed=0
while :; do
 i=$((i+1))
 # Identify and run the latest completed build from the native checkout.
 binary="${CARGO_TARGET_DIR:-target}/debug/desktop"
 before="$(sha256sum "$binary" | cut -d' ' -f1)"
 theme=Breeze-Dark
 if ((i%3==0)); then theme=Adwaita; fi
 file="$out/cycle-$i.log"
 if GTK_THEME="$theme" timeout 18 "$binary" --smoke >"$file" 2>&1 &&
    ! grep -Eiq 'GtkGizmo.*slider.*reported min|Theme parser|Gtk-CRITICAL|panicked' "$file"; then
   status=pass
 else
   status=fail; failed=$((failed+1))
 fi
 printf '%s cycle=%s theme=%s build=%s result=%s\n' "$(date -u -Is)" "$i" "$theme" "$before" "$status" >>"$out/run.log"
 remaining=$((until_timestamp-$(date +%s)))
 if ((remaining<=0)); then break; fi
 if ((remaining>105)); then remaining=105; fi
 sleep "$remaining"
done
printf 'Finished %s; cycles=%s failures=%s\n' "$(date -u -Is)" "$i" "$failed" >>"$out/run.log"
test "$failed" -eq 0
