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
# Native Wayland is the default target. Do not silently skip an X11 gate
# when the owner explicitly requests one.
tools/project_audit.sh "$out/project-audit" | tee "$out/project-audit.log"
python3 tools/catalog_coverage.py > "$out/catalog-coverage.json"
cargo test --locked --offline -p demon-planner-mcp verified_catalog_exact_and_prefix -- --ignored > "$out/mcp-real-catalog.log" 2>&1 || { cat "$out/mcp-real-catalog.log"; exit 1; }
if [[ "${EXILE_RUN_X11_QA:-0}" == 1 ]]; then
    tools/native_qa.sh "$out/native" | tee "$out/native.log"
fi
tools/wayland_qa.sh "$out/wayland" | tee "$out/wayland.log"
sha256sum "${CARGO_TARGET_DIR:-target}/debug/desktop" "${CARGO_TARGET_DIR:-target}/debug/demon-planner-mcp" > "$out/binaries.sha256"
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

