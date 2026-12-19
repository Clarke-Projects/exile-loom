#!/usr/bin/env bash
# F3 probe harness — durable repo copy of the proven scratch harness
# (3/3 green ×2 runs on 2026-12-19, master 3ed735b). Reusable as the
# acceptance-probe template for the crafting-UI transfer items T1/T2
# (see coordination/CRAFTING_UI_TRANSFER_ANALYSIS_2026-12-19.md).
#
# ONE PROCESS PER TEST: GTK permits a single init from a single thread
# per process, and libtest moves tests across threads — batching display
# tests in one binary aborts with "Attempted to initialize GTK from two
# different threads".
#
# QA tools: EXILE_QA_TOOLS overrides the tool root (default
# /tmp/exile-qa-tools). Restore Xvfb from the frostguard cache with:
#   mkdir -p /tmp/exile-qa-tools && cp -a ~/.cache/frostguard-tools/usr /tmp/exile-qa-tools/
# Scratch dir: F3_PROBE_TMP overrides (default ~/.hermes/cache/scratch/f3-probe).
# Run AFTER the cargo-test gate (target-dir lock).
set -uo pipefail
cd "$(git rev-parse --show-toplevel 2>/dev/null || pwd)"
tmp="${F3_PROBE_TMP:-$HOME/.hermes/cache/scratch/f3-probe}"
rm -rf "$tmp"; mkdir -p "$tmp"
QA="${EXILE_QA_TOOLS:-/tmp/exile-qa-tools}"
[ -x "$QA/usr/bin/Xvfb" ] || { echo "QA tools missing at $QA (restore from ~/.cache/frostguard-tools)"; exit 1; }
"$QA/usr/bin/Xvfb" -displayfd 3 -screen 0 1280x900x24 -nolisten tcp 3>"$tmp/display" >"$tmp/xvfb.log" 2>&1 &
xv=$!
trap 'kill $xv 2>/dev/null || true' EXIT
for i in $(seq 1 70); do test -s "$tmp/display" && break; sleep .1; done
test -s "$tmp/display" || { echo "XVFB FAILED"; cat "$tmp/xvfb.log"; exit 1; }
export DISPLAY=":$(cat "$tmp/display")" GDK_BACKEND=x11 GSK_RENDERER=cairo \
  GTK_THEME=Breeze-Dark GTK_A11Y=none G_DEBUG=fatal-criticals \
  XDG_CONFIG_HOME="$tmp/config" XDG_DATA_HOME="$tmp/data" \
  XDG_CACHE_HOME="$tmp/cache" XDG_STATE_HOME="$tmp/state" \
  XDG_DATA_DIRS="$QA/usr/share:/usr/local/share:/usr/share"
sleep 0.5

echo "=== ENUMERATING F3 TESTS ==="
# Add future T1/T2 acceptance probes to this pattern.
names=$(cargo test -p desktop --bin desktop -- --list 2>/dev/null \
  | grep ": test$" | awk -F': test' '{print $1}' \
  | grep -E "native_f3_openbase|native_workbench_regal|native_use_item_reports")
echo "$names" | sed 's/^/  /'
[ -n "$names" ] || { echo "NO TESTS MATCHED — compile error?"; exit 1; }

: > "$tmp/results.txt"
echo "=== RUNNING ONE PROCESS PER TEST ==="
for t in $names; do
  out=$(cargo test -p desktop --bin desktop -- --ignored --exact "$t" 2>&1 \
        | grep -E "^test result" | head -1)
  line="  ${t##*.} -> ${out:-NO RESULT LINE}"
  echo "$line"
  echo "$line" >> "$tmp/results.txt"
done
passed=$(grep -c "1 passed" "$tmp/results.txt" || true)
total=$(wc -l < "$tmp/results.txt" | tr -d ' ')
echo "SUMMARY: passed=${passed:-0} of ${total:-0}"
echo "F3_PROBE_DONE"
