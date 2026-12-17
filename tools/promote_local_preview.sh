#!/usr/bin/env bash
# Stage/test/promote inside this checkout only. No live desktop settings or
# registered apps change. A failure leaves the last verified current link intact.
set -euo pipefail
cd "$(dirname -- "$0")/.."
root=$PWD
out="$root/releases"
revision="${1:?run tools/release_check.sh; a verified source commit is required}"
[[ "$#" == 2 ]] || { echo 'Missing initial current pointer; use the release gate.' >&2; exit 1; }
initial_current="$2"
clean_revision() {
    [[ "$(git rev-parse --verify HEAD)" == "$revision" &&
       -z "$(git status --porcelain --untracked-files=normal)" ]] ||
        { echo 'Checkout changed during QA; rerun the gates.' >&2; exit 1; }
}
mkdir -p "$out"
exec 9>"$out/.promotion.lock"
flock -n 9 || { echo 'Another release is staging; leave the active release alone.' >&2; exit 1; }
clean_revision
stamp="$(date -u +%Y%m%dT%H%M%SZ)-$$"
incoming="$out/$stamp"
cargo build --locked --offline --release -p desktop -p demon-planner-mcp
layouts="$root/data/layouts-73854d1d-v1"
if [[ ! -d "$layouts" ]]; then cargo xtask stage-layouts "$layouts"; fi
cargo xtask verify-layouts "$layouts"
python3 tools/stage_linux_bundle.py --binary "${CARGO_TARGET_DIR:-target}/release/desktop" --mcp-binary "${CARGO_TARGET_DIR:-target}/release/demon-planner-mcp" --layouts "$layouts" --output-root "$incoming" --no-archive --source-revision "$revision"
tmp="$(mktemp -d)"
"${XVFB:-Xvfb}" -displayfd 3 -screen 0 1280x900x24 -nolisten tcp 3>"$tmp/display" >"$tmp/xvfb.log" 2>&1 & xv=$!
trap 'kill "$xv" 2>/dev/null || true' EXIT
for i in {1..70}; do test -s "$tmp/display" && break; sleep .1; done
test -s "$tmp/display" || { cat "$tmp/xvfb.log"; exit 1; }
export DISPLAY=":$(cat "$tmp/display")" GDK_BACKEND=x11 GTK_THEME=Breeze-Dark GTK_A11Y=none GSK_RENDERER=cairo
sh tools/smoke_linux_bundle.sh "$incoming/demon-magus-linux" > "$incoming/qa.log" 2>&1 || { cat "$incoming/qa.log"; exit 1; }
# Test a second time without forcing Cairo so we validate the actual launch defaults.
mkdir -p "$tmp/fresh/config" "$tmp/fresh/data"
(
cd "$tmp"
env -u GSK_RENDERER -u GDK_DISABLE XDG_CONFIG_HOME="$tmp/fresh/config" XDG_DATA_HOME="$tmp/fresh/data" G_DEBUG=fatal-warnings timeout 40 "$incoming/demon-magus-linux/bin/exile-loom" --smoke
) > "$incoming/default-renderer.log" 2>&1 || { cat "$incoming/default-renderer.log"; exit 1; }
grep -q 'all ten pages' "$incoming/default-renderer.log"
if [[ -n "${EXILE_HTML_PARITY_OUT:-}" ]]; then
    PYTHONDONTWRITEBYTECODE=1 python3 tools/cross_app_parity.py \
        --html-root "$root/../My build" --bundle "$incoming/demon-magus-linux" \
        --output "$EXILE_HTML_PARITY_OUT"
fi
if [[ "${EXILE_RUN_CANVAS_QA:-0}" == 1 ]]; then
    timeout 100 tools/passive_canvas_qa.sh "${EXILE_CANVAS_QA_OUT:-$tmp/canvas}" \
        "$incoming/demon-magus-linux/bin/exile-loom"
fi
if [[ -n "${EXILE_HUB_QA_OUT:-}" ]]; then
    timeout 45 tools/passive_hub_qa.sh "$EXILE_HUB_QA_OUT" "$incoming/demon-magus-linux/bin/exile-loom"
fi
if [[ -n "${EXILE_SKILL_QA_OUT:-}" ]]; then
    timeout 70 tools/skill_gems_qa.sh "$EXILE_SKILL_QA_OUT" "$incoming/demon-magus-linux/bin/exile-loom"
fi
clean_revision
[[ "$(readlink "$out/current" || true)" == "$initial_current" ]] ||
    { echo 'Another promotion changed the launcher during QA; no overwrite.' >&2; exit 1; }
ln -s -- "$stamp/demon-magus-linux" "$out/.current-$stamp"
mv -Tf -- "$out/.current-$stamp" "$out/current"
printf '%s\n' "Verified local preview: $root/Run Exile Loom ($stamp)"
