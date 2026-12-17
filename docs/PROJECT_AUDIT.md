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

Use **BugStalker** (`bs`) on a disposable process, never the running app with
an owner's profile. For a known source-frame smoke:

1. Build the patch tests with source info: `cargo test --locked --offline -p patches --no-run`.
2. Run `bs TEST_EXECUTABLE -- --exact current::pull::tests::archive_surfaces_missing_and_mislabeled_pages`.
3. Break on the regression's first source line in `pull.rs`, run, get a
   backtrace, then continue. Verify both the expected breakpoint and a passing
   test. An attach blocked by the OS is not a pass.

For UI changes, run the focused GTK tests and recheck through the packaged
launcher on an isolated XDG profile. Hashes, linters and unit tests cannot
verify a click or rendered layout.


For decoder regressions, repeat the packaged GTK smoke under the restricted
`XDG_DATA_DIRS` that previously hid the desktop WebP plugin. The exact hub
sprites must load and the real reward socket must open. The project raster
loader uses the bounded [libwebp decode API](https://developers.google.com/speed/webp/docs/api),
not substitute art. The QA exception for Xvfb's duplicate-frame warning
does not apply to criticals or other warnings.
