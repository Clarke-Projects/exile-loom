# Exile Loom project audit

From the Linux app directory, run `tools/project_audit.sh /tmp/exile-audit`.
Use a reusable external `CARGO_TARGET_DIR` to avoid growing the checkout.
The release gate also runs these checks. It runs the workspace tests in its
native matrix, so it avoids running the same headless tests twice.

- **Bacon** runs locked, offline Clippy on every Rust workspace target and
  feature. The audit checks the child Cargo exit marker: Bacon can exit cleanly
  after a failed job. Warnings fail this gate and remain visible in the report.
- **Python AST**, **Python compilation**, **Ruff**, **ty** and **pytest** cover
  the first-party Python tools and tests, without writing caches into source
  directories. `ast` means the Python standard-library parser, not a second
  assumed executable.
- **ast-grep** inventories ignored Rust results structurally. Review those
  matches: an intentionally discarded paint result differs from a dropped
  database, calculation, or navigation error.
- **Source integrity** verifies Git objects, checkout diffs, the locked catalog
  seed, and the passive layout manifests and layers. Packaged verification
  additionally checks the bundle's own SHA256SUMS.

## BugStalker and the native UI

BugStalker (`bs`) is a **manual debugger check**, not one of the automated
`project_audit.sh` results. A native release should record its own debugger
evidence for the changed path; this headless fixture only verifies that the
debugger can stop and unwind a real Exile Loom test. Do not attach to the
owner's running app or use the owner's save profile.

From the Linux app directory, build an offline, debug-symbol-enabled test
binary and select it from Cargo's output (not by taking the newest executable
in a shared target directory). This fixture uses no network or save profile.

```bash
set -euo pipefail
out=$(mktemp -d "${TMPDIR:-/tmp}/exile-bugstalker.XXXXXX")
git rev-parse HEAD > "$out/source-revision.txt"
bs --version > "$out/bugstalker-version.txt"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$out/target}"
export CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0
cargo --config 'profile.test.package.patches.debug=1' test \
  --locked --offline -p patches --lib --no-run --message-format=json > "$out/build.json"
exe=$(jq -er 'select(.reason=="compiler-artifact" and .target.name=="patches" and
  .profile.test and .executable!=null) | .executable' "$out/build.json")
printf '%s\n' "$exe" > "$out/executable.txt"
rg -nF 'walk_current(&mut report, |_| Ok(response(first.clone' crates/patches/src/current/pull.rs
script --quiet --return --flush \
  --command "bs '$exe' -- --exact current::pull::tests::archive_surfaces_missing_and_mislabeled_pages --nocapture" \
  "$out/bugstalker.log"
```

At the `(bs)` prompt, use `break pull.rs:479` (use the line printed above if
it moves), then `run`, `backtrace`, `continue`, and `quit`. The breakpoint
must actually be hit, the backtrace must resolve the named regression source
frame, exactly one test must pass, and the debuggee must exit 0. An OS-denied
trace, unresolved frame, or zero tests run is not a pass. Inspect the
debuggee's exit in the transcript: `script --return` reports the debugger's
exit, not necessarily the debuggee's.

Use the same method for a focused Rust test of the affected native module,
then recheck UI changes separately through `Run Exile Loom` in an isolated
XDG profile. Hashes, linters and unit tests cannot verify a click or rendered
layout. Preserve the revision, tool version and transcript in the release's
`coordination/native-linux-verification-YYYY-MM-DD/<task>/` evidence folder
(one level above the Linux app checkout); do not report an earlier transcript
as a check of a later release. The round-socket source-frame example is
`native-linux-verification-2026-12-17/round-sockets-and-app-audit/bugstalker-pass.log`.

For decoder regressions, repeat the packaged GTK smoke under the restricted
`XDG_DATA_DIRS` that previously hid the desktop WebP plugin. The exact hub
sprites must load and the real reward socket must open. The project raster
loader uses the bounded [libwebp decode API](https://developers.google.com/speed/webp/docs/api),
not substitute art. The QA exception for Xvfb's duplicate-frame warning
does not apply to criticals or other warnings.
