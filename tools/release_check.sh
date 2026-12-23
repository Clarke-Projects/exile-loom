#!/usr/bin/env bash
# Full private release gate. Only the last verified project-local bundle is
# promoted; no changes to the game, live XDG profile, or desktop registration.
set -euo pipefail
out="${1:?pass a fresh QA output directory}"
mkdir -p "$out"; out="$(cd "$out" && pwd)"
cd "$(dirname "$0")/.."
if [[ -n "$(git status --porcelain --untracked-files=normal)" ]]; then
    echo 'Release QA requires a clean, committed checkout.' >&2
    exit 1
fi
revision="$(git rev-parse --verify HEAD)"
initial_current="$(readlink releases/current || true)"
EXILE_AUDIT_RUST_TESTS_IN_NATIVE_QA=1 tools/project_audit.sh "$out/project-audit" | tee "$out/project-audit.log"
tests=(tools/native_qa.sh "$out/native")
"${tests[@]}" | tee "$out/native.log"
tools/wayland_qa.sh "$out/wayland" | tee "$out/wayland.log"
tools/wayland_extended_qa.sh "$out/wayland-extended" | tee "$out/wayland-extended.log"
tools/passive_perf_gate.sh | tee "$out/tree-1080p.log"
PASSIVE_QA_WINDOW_HEIGHT=883 PASSIVE_QA_WIDE_ZOOM=1 tools/passive_perf_gate.sh | tee "$out/tree-wide-zoom.log"
if [[ "${EXILE_RUN_HTML_PARITY:-0}" == 1 ]]; then
    export EXILE_HTML_PARITY_OUT="$out/cross-app"
fi
if [[ "${EXILE_RUN_CANVAS_QA:-0}" == 1 ]]; then
    export EXILE_CANVAS_QA_OUT="$out/canvas"
fi
if [[ -n "${OPENBOX:-}" ]]; then
    export EXILE_HUB_QA_OUT="${EXILE_HUB_QA_OUT:-$out/hub}"
    if command -v tesseract >/dev/null; then
        export EXILE_SKILL_QA_OUT="${EXILE_SKILL_QA_OUT:-$out/skills}"
    fi
fi
tools/promote_local_preview.sh "$revision" "$initial_current" | tee "$out/promotion.log"

