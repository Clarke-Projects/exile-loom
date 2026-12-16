# Private, offline Linux staging

Build and stage a local QA bundle, without registering a desktop application, touching the game or writing into the real XDG data directories:

```sh
python3 tools/stage_linux_bundle.py --build
# Or package an already-tested native ELF, without invoking Cargo:
python3 tools/stage_linux_bundle.py --binary target/debug/desktop
```

`--build` invokes Cargo with `--offline --locked --release` in a temporary target directory. The workstation needs a compatible Rust toolchain, cached crate sources, GTK and SQLite development headers, and Python 3.11 or later. No tools or dependencies are downloaded or installed by this script. The default output is a fresh, mode-0700 directory under the temporary directory, printed by the tool. A named `--output-root` must not exist, and `--no-archive` stages only the directory.

The bundle holds the native ELF plus a relocatable launcher in `bin/demon-magus`, the eleven checksum- and SQLite-integrity-verified catalog modules, and only the runtime PNG/WebP preview assets read from disk. Other current planner artwork and fixtures are already embedded in the binary. Staging adds a desktop-entry template and an original SVG icon in their standard prefix-relative directories; it does not install or register either. The desktop entry uses `Exec=demon-magus`, so eventual registration assumes `bin` on PATH and that the icon is visible to the desktop icon search path. To run without registration, launch `bin/demon-magus` directly. The launcher resolves its own path and supplies the sibling data and artwork directories, including on launch through a symlink.

Archive order, owner, modes and timestamps are normalized. Using the same binary bytes and source files produces an identical archive; this does not assert compiler-level reproducible binaries across Rust versions, build environments, or source paths. `SHA256SUMS` covers the staged files, and `BUNDLE-METADATA.json` records the release and ELF architecture/hash.

## Relocation QA

With a working local GTK display:

```sh
sh tools/smoke_linux_bundle.sh /tmp/.../demon-magus-linux
```

The smoke harness verifies package hashes, validates `.desktop` metadata when `desktop-file-validate` is available, and invokes a symlink to the launcher from a fresh working directory with an isolated XDG home. It leaves the existing planner database alone. With local `strace`, it additionally requires actual successful opens of packaged banner/gear/gem artwork and the tree database and rejects accidental checkout preview/data reads. Breeze/Cairo are the test defaults to avoid unrelated graphics overlay warnings; override them with `GTK_THEME` and `GSK_RENDERER` for another local test.

The bundle is for this workstation's QA, **not an installer or public distribution**. It uses system shared libraries, is not a Flatpak/AppImage, has no cross-distribution guarantee, and may contain embedded user-specific project data and third-party game artwork. Review those rights and files before sharing. Neither staging nor the smoke command installs into `~/.local`.
