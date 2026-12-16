#!/bin/sh
# Optional SDK-backed QA; production app only needs the dynamically loaded .so.
set -eu
source_dir=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT HUP INT TERM
mkdir "$tmp/src"
cp "$source_dir/Cargo.toml" "$tmp/Cargo.toml"
cp "$source_dir"/src/*.rs "$tmp/src/"
cargo build --offline --manifest-path "$tmp/Cargo.toml"
# Deliberate shell expansion of pkg-config's whitespace-separated flags.
cc $(pkg-config --cflags sdl3) -Wall -Wextra -Werror -c "$source_dir/tests/virtual_pad.c" -o "$tmp/helper.o"
cp "$source_dir/tests/virtual_runner.rs.fixture" "$tmp/runner.rs"
rustc --edition 2024 "$tmp/runner.rs" \
    -L "dependency=$tmp/target/debug/deps" \
    --extern "gamepad=$tmp/target/debug/libgamepad.rlib" \
    -C "link-arg=$tmp/helper.o" \
    $(pkg-config --libs sdl3) -o "$tmp/virtual-smoke"
"$tmp/virtual-smoke"
