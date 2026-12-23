#!/usr/bin/env bash
# Read-only project audit except for the configured Cargo cache and report dir.
# Fails closed for missing tools, malformed output, or failed required checks.
set -euo pipefail
out="${1:?Usage: tools/project_audit.sh OUTPUT_DIRECTORY}"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
cd "$(dirname -- "$0")/.."
export PYTHONDONTWRITEBYTECODE=1 PYTEST_DISABLE_PLUGIN_AUTOLOAD=1
export CARGO_INCREMENTAL="${CARGO_INCREMENTAL:-0}"
export CARGO_PROFILE_DEV_DEBUG="${CARGO_PROFILE_DEV_DEBUG:-0}"
export CARGO_PROFILE_TEST_DEBUG="${CARGO_PROFILE_TEST_DEBUG:-0}"
failed=0
run() {
    local name="$1" code=0
    shift
    "$@" >"$out/$name.log" 2>&1 || code=$?
    if (( code == 0 )); then
        printf 'PASS %s\n' "$name"
    else
        printf 'FAIL %s (%s): %s/%s.log\n' "$name" "$code" "$out" "$name"
        failed=1
    fi
}
python_ast() {
    python3 - <<'PY'
import ast
from pathlib import Path
import subprocess

files = sorted(Path(name.decode()) for name in subprocess.check_output(
    ["git", "ls-files", "-z", "--", "*.py"]).split(b"\0") if name)
for path in files:
    ast.parse(path.read_bytes(), filename=str(path))
print(f"Parsed {len(files)} tracked Python sources with stdlib ast.")
PY
}
python_compile() {
    PYTHONPYCACHEPREFIX="$out/pycache" PYTHONDONTWRITEBYTECODE=0 \
        python3 -m compileall -q tools tests/python || return $?
    printf '%s\n' 'Python compilation finished.'
}
rust_ast_review() {
    local status=0
    ast-grep run -l rust -p 'let _ = $CALL;' crates --json=stream >"$out/rust-ignored-results.jsonl" || status=$?
    # ast-grep returns 1 for a successful scan with no matches.
    if (( status > 1 )); then return "$status"; fi
    printf 'Reviewed structural inventory: %s ignored-result patterns. These are review candidates, not automatically defects.\n' \
        "$(wc -l <"$out/rust-ignored-results.jsonl")"
}
workspace_clippy() {
    local output="$out/bacon-job.log" code=0
    timeout 240 bacon --headless --offline --no-listen -E -j workspace-audit >"$output" 2>&1 || code=$?
    cat "$output"
    # Bacon observes the job; quitting Bacon itself is not evidence that Clippy ran.
    if (( code != 0 )); then return "$code"; fi
    grep -Fxq 'EXILE_LOOM_CLIPPY_STATUS=0' "$output"
}
source_integrity() {
    git fsck --full --no-dangling &&
    python3 tools/check_native_qa_registry.py &&
    cargo xtask verify &&
    cargo xtask verify-layouts "$PWD/data/layouts-73854d1d-v1" &&
    python3 tools/export_gem_picker.py --check &&
    python3 tools/export_weapon_attack_curves.py --check &&
    python3 tools/export_skill_damage_curves.py --check &&
    python3 tools/export_ascendancy_skill_grants.py --check &&
    python3 tools/verify_minion_basic_timing.py "$PWD/../My build/skill-editor/Minions.lua" "$PWD/../My build/skill-editor/pob-skill-sources.tar.gz" &&
    python3 tools/export_minion_conditions.py "$PWD/../My build/skill-editor/Minions.lua" "$PWD/../My build/skill-editor/pob-skill-sources.tar.gz" --check &&
    python3 tools/export_minion_commands.py \
        --pob-archive "$PWD/../My build/skill-editor/pob-skill-sources.tar.gz" \
        --repoe-archive "$PWD/../My build/poe2-data/source_snapshot.tar.gz" --check &&
    python3 tools/export_item_skill_heart_of_ice.py \
        --pob-archive "$PWD/../My build/skill-editor/pob-skill-sources.tar.gz" \
        --pob-gear-archive "$PWD/../My build/gear-editor/pob-gear-sources.tar.gz" \
        --repoe-archive "$PWD/../My build/poe2-data/source_snapshot.tar.gz" --check &&
    python3 tools/export_staged_releases.py \
        --pob-archive "$PWD/../My build/skill-editor/pob-skill-sources.tar.gz" \
        --repoe-archive "$PWD/../My build/poe2-data/source_snapshot.tar.gz" --check &&
    python3 tools/export_support_reservation.py \
        --pob-archive "$PWD/../My build/skill-editor/pob-skill-sources.tar.gz" --check &&
    python3 tools/export_secondary_triggers.py \
        --pob-archive "$PWD/../My build/skill-editor/pob-skill-sources.tar.gz" \
        --repoe-archive "$PWD/../My build/poe2-data/source_snapshot.tar.gz" --check &&
    python3 tools/export_heralds.py \
        --catalog "$PWD/data/poe2-1.0.0.4-native-seed-v1" \
        --pob-archive "$PWD/../My build/skill-editor/pob-skill-sources.tar.gz" \
        --repoe-archive "$PWD/../My build/poe2-data/source_snapshot.tar.gz" --check &&
    python3 tools/export_meta_events.py \
        --catalog "$PWD/data/poe2-1.0.0.4-native-seed-v1" \
        --pob-archive "$PWD/../My build/skill-editor/pob-skill-sources.tar.gz" \
        --repoe-archive "$PWD/../My build/poe2-data/source_snapshot.tar.gz" --check &&
    python3 tools/verify_timed_dot.py \
        --catalog "$PWD/data/poe2-1.0.0.4-native-seed-v1" \
        --pob-archive "$PWD/../My build/skill-editor/pob-skill-sources.tar.gz" \
        --repoe-archive "$PWD/../My build/poe2-data/source_snapshot.tar.gz" &&
    python3 tools/export_scheduled_hit.py \
        --catalog "$PWD/data/poe2-1.0.0.4-native-seed-v1" \
        --pob-archive "$PWD/../My build/skill-editor/pob-skill-sources.tar.gz" \
        --repoe-archive "$PWD/../My build/poe2-data/source_snapshot.tar.gz" --check &&
    python3 tools/export_uninfused_hits.py \
        --catalog "$PWD/data/poe2-1.0.0.4-native-seed-v1" \
        --pob-archive "$PWD/../My build/skill-editor/pob-skill-sources.tar.gz" \
        --repoe-archive "$PWD/../My build/poe2-data/source_snapshot.tar.gz" --check &&
    python3 tools/export_repeatable_projectile.py \
        --catalog "$PWD/data/poe2-1.0.0.4-native-seed-v1" \
        --pob-archive "$PWD/../My build/skill-editor/pob-skill-sources.tar.gz" \
        --repoe-archive "$PWD/../My build/poe2-data/source_snapshot.tar.gz" --check &&
    python3 tools/export_default_weapon.py \
        --catalog "$PWD/data/poe2-1.0.0.4-native-seed-v1" \
        --pob-archive "$PWD/../My build/skill-editor/pob-skill-sources.tar.gz" \
        --repoe-archive "$PWD/../My build/poe2-data/source_snapshot.tar.gz" --check &&
    python3 tools/export_spectre_projectile.py \
        --catalog "$PWD/data/poe2-1.0.0.4-native-seed-v1" \
        --pob-archive "$PWD/../My build/skill-editor/pob-skill-sources.tar.gz" \
        --repoe-archive "$PWD/../My build/poe2-data/source_snapshot.tar.gz" --check
}
run git-diff git diff --check HEAD
run rustfmt cargo fmt --all -- --check
run python-ast python_ast
run python-compilation python_compile
run ruff ruff check --no-cache tools tests/python
run ty ty check tools tests/python
run pytest pytest -q -p no:cacheprovider
run ast-grep rust_ast_review
run source-integrity source_integrity
run bacon workspace_clippy
if [[ "${EXILE_AUDIT_RUST_TESTS_IN_NATIVE_QA:-0}" == 1 ]]; then
    echo 'Rust workspace tests will run in native_qa.sh.'
else
    run rust-tests cargo test --locked --offline --workspace
fi
exit "$failed"
