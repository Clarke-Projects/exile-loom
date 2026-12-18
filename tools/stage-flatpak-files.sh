#!/usr/bin/env bash
# Stage the Flatpak package inputs into flatpak/files/ (gitignored):
# prebuilt release binaries + the checksum-verified dataset + runtime
# artwork, plus the small package files (desktop entry, icon, metainfo).
#
# Usage: ./tools/stage-flatpak-files.sh [PREFIX]
#   PREFIX  a staged install to copy binaries/data/assets from
#           (default: ~/.local/share/exile-loom — what tools/install.sh
#           produces; run tools/install.sh first so the binaries are
#           current with the checkout).
set -euo pipefail
cd -- "$(dirname -- "$(readlink -f -- "$0")")/.."
ROOT="$PWD"
PREFIX="${1:-${XDG_DATA_HOME:-$HOME/.local/share}/exile-loom}"

[ -x "$PREFIX/target/release/desktop" ] || {
  echo "No staged install at $PREFIX — run ./tools/install.sh first." >&2; exit 1; }
[ -d "$PREFIX/data/poe2-1.0.0.4-native-seed-v1" ] || {
  echo "Staged install has no dataset ($PREFIX/data)." >&2; exit 1; }

FLATPAK="$ROOT/flatpak"
FILES="$FLATPAK/files"
mkdir -p "$FILES/bin"

install -m 0755 "$PREFIX/target/release/desktop" "$FILES/bin/desktop"
install -m 0755 "$PREFIX/target/release/demon-planner-mcp" "$FILES/bin/demon-planner-mcp"

# Dataset + artwork: refresh in place (rsync keeps re-staging cheap).
if command -v rsync >/dev/null 2>&1; then
  rsync -a --delete "$PREFIX/data/" "$FILES/data/"
  rsync -a --delete "$PREFIX/assets/" "$FILES/assets/"
else
  rm -rf "$FILES/data" "$FILES/assets"
  cp -a "$PREFIX/data" "$FILES/data"
  cp -a "$PREFIX/assets" "$FILES/assets"
fi

cp "$FLATPAK/io.github.demonmagus.Planner.desktop" "$FILES/"
cp "$FLATPAK/io.github.demonmagus.Planner.metainfo.xml" "$FILES/"
# Official app icon (APP_ID-named file first; planner.svg is the fallback).
FLATPAK_ICON="$ROOT/assets/branding/io.github.demonmagus.Planner.svg"
[ -f "$FLATPAK_ICON" ] || FLATPAK_ICON="$ROOT/assets/branding/planner.svg"
cp "$FLATPAK_ICON" "$FILES/icon.svg"

echo "Staged flatpak/files/ from $PREFIX:"
du -sh "$FILES" | cut -f1
echo "Build with: cd flatpak && flatpak-builder --user --install build-dir io.github.demonmagus.Planner.yml"