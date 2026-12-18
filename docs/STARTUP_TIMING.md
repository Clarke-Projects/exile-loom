# Native startup timing and deferred pages

Set `EXILE_LOOM_TIMING=1` for the process to emit local `EXILE_TIMING` records to stderr. The default is off. These records contain phase names, page names, and times only; they do not contain build names, paths, or catalog records. The option does not change the renderer or skip data verification.

- `first_gtk_after_paint`: the first GTK frame-clock after-paint notification observed after preparing a window view, for the page still selected at that notification. `at_ms` is measured from the process entering `main`, not shell invocation.
- `page_gtk_after_paint`: the analogous notification after a later visible-page change. A page replaced before it paints is not reported as painted. `request_ms` is from arming the frame probe, not physical input latency. A synchronous first-use mount can occur before this probe is armed; its separate `construct_*` phase records that work.
- `phase`: elapsed app work for catalog verification, store/active record opening, active workspace setup, initial window composition, and Codex or Crafting construction when selected. The composition phase includes its child phases; do not sum them.

GTK after-paint does **not** establish KWin presentation, monitor scanout, FPS, or click-to-photon latency.

## Reproduce the comparison

Build an optimized binary at eager baseline `0657258` and another including `19e6638`:

```bash
cargo build --offline --locked --release -p desktop
# Copy each ELF before building the other revision.
EXILE_TIMING_REPEATS=5 bash tools/startup_timing_qa.sh /path/to/evidence /path/to/eager /path/to/deferred
```

The runner uses a private KWin Wayland output (1920×1080), a private D-Bus session, and a fresh XDG profile for each launch. Both ELFs share the same validated pinned catalog and assets. It warms each mode, rotates pair order, and saves the hashes, raw logs, and per-page medians. It does not flush host file/driver caches. Existing personal builds and app settings are not used.

## Measured result on the project computer

Separate optimized binaries, default GTK renderer, Breeze Dark, five paired repeats for each initial page:

| Initial page | Eager first GTK after-paint | Deferred first GTK after-paint | Median paired difference, eager minus deferred |
|---|---:|---:|---:|
| Builds | 1987 ms | 1780 ms | 126 ms earlier (5/5 pairs) |
| Codex | 1879 ms | 1858 ms | 46 ms earlier, mixed pairs |
| Crafting | 1801 ms | 1800 ms | 30 ms earlier, mixed pairs |

On Builds, composition fell from a median 864 ms to 746 ms. Eager Codex and Crafting construction medians were 30.5 ms and 53.7 ms; neither phase appeared in any of the five deferred Builds logs. Direct entry mounted only the requested page. Direct-page ranges overlap, so these results do not establish a general first-use speedup. Catalog integrity verification remained synchronous and unchanged. Active-workspace construction remained the largest measured child phase (491 ms median on deferred Builds), a better target for a separate, carefully measured follow-up.

The native regression exercises real GTK navigation, a first exact-ID Codex deep link, preserved Crafting notebook state and Codex search, and direct Patch archive entry. The optimized candidate completed the ten-tab smoke in private Wayland under both Breeze Dark and Breeze Light. No source changes were installed, and no display quality or renderer was downgraded.
