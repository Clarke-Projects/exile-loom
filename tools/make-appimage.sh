#!/usr/bin/env bash
# Build a distributable Exile Loom AppImage — from source on a clean clone.
#
# Usage: ./tools/make-appimage.sh [PREFIX] [OUTPUT]
#   PREFIX  staged install to package (default: ~/.local/share/exile-loom,
#           what tools/install.sh produces). When it is missing, or its
#           binaries predate this checkout, tools/ensure-fresh-install.sh
#           rebuilds from source automatically — one command, no manual
#           install step.
#   OUTPUT  destination .AppImage (default: dist/ExileLoom-x86_64.AppImage).
#
# linuxdeploy + appimagetool are fetched on first use into
# ${APPIMAGE_TOOLS:-$HOME/.cache/exile-appimage-tools} from the upstream
# GitHub releases and verified against tools/appimage-tools.sha256 — the
# exact tool binaries the shipped artifacts were built with (upstream
# publishes no checksums and tracks "latest", so drift fails loudly).
#
# Layout note: the dataset and artwork live at the AppImage root
# (/data, /assets) because catalog::default_release and
# catalog_art::assets_subdir walk up from the executable (up to four
# levels) — inside the mounted AppImage that is usr/bin -> usr -> root.
set -euo pipefail
cd -- "$(dirname -- "$(readlink -f -- "$0")")/.."
ROOT="$PWD"
PREFIX="${1:-${XDG_DATA_HOME:-$HOME/.local/share}/exile-loom}"
OUT="$(realpath -ms -- "${2:-$ROOT/dist/ExileLoom-x86_64.AppImage}")"
TOOLS="${APPIMAGE_TOOLS:-$HOME/.cache/exile-appimage-tools}"

# One command from source: build/install when the staged prefix is missing
# or older than the checkout (shared helper; the Flatpak bundle script
# uses the same one).
bash "$ROOT/tools/ensure-fresh-install.sh" "$PREFIX"
[ -x "$PREFIX/target/release/desktop" ] || {
  echo "ensure-fresh-install did not produce $PREFIX/target/release/desktop." >&2; exit 1; }
[ -d "$PREFIX/data/poe2-1.0.0.4-native-seed-v1" ] || {
  echo "Staged install has no dataset ($PREFIX/data)." >&2; exit 1; }

# Official app icon (install.sh-style lookup: APP_ID-named file first).
ICON="$ROOT/assets/branding/io.github.demonmagus.Planner.svg"
[ -f "$ICON" ] || ICON="$ROOT/assets/branding/planner.svg"

# Every build extracts only the checksum-verified AppImages into a fresh
# directory. Cached extracted runtimes can be stale or modified independently
# of their original, and a fresh download must be checked before execution.
TOOLS="$(realpath -ms -- "$TOOLS")"
mkdir -p "$TOOLS" "$ROOT/dist"
WORK="$(mktemp -d "$ROOT/dist/.appimage-work.XXXXXX")"
OUTPUT_STAGE=""
cleanup() {
  rm -rf -- "$WORK"
  if [[ -n "$OUTPUT_STAGE" ]]; then rm -rf -- "$OUTPUT_STAGE"; fi
}
trap cleanup EXIT
PIN="$ROOT/tools/appimage-tools.sha256"
[ -f "$PIN" ] || { echo "Missing packaging-tool checksum pin file: $PIN" >&2; exit 1; }
verify_tool() {
  local name="$1" file="$2" want got
  want=$(awk -v k="$name" '$2 == k { print $1 }' "$PIN")
  if [[ ! "$want" =~ ^[0-9a-f]{64}$ ]]; then
    echo "Missing, malformed or duplicate checksum pin for $name" >&2
    return 1
  fi
  if [[ ! -f "$file" || -L "$file" ]]; then
    echo "Packaging tool must be a regular file: $file" >&2
    return 1
  fi
  got=$(sha256sum < "$file" | cut -d' ' -f1)
  if [[ "$got" != "$want" ]]; then
    printf 'Checksum mismatch for %s:\n  pinned: %s\n  found:  %s\n' "$name" "$want" "$got" >&2
    return 1
  fi
  printf '  %s: pinned checksum OK\n' "$name"
}
prepare_tool() {
  local name="$1" url="$2" extracted="$3" file="$TOOLS/$1" download
  if [[ ! -e "$file" && ! -L "$file" ]]; then
    echo "Fetching $name ..."
    download="$WORK/$name.download"
    curl -sL --fail -o "$download" "$url"
    verify_tool "$name" "$download"
    chmod 0755 "$download"
    # The cache contains only verified downloads; a later independent build
    # will verify even a previously cached file before extracting it.
    mv -T -- "$download" "$file"
  fi
  verify_tool "$name" "$file"
  [ -x "$file" ] || chmod 0755 "$file"
  mkdir "$extracted"
  (cd "$extracted" && "$file" --appimage-extract >/dev/null)
  test -x "$extracted/squashfs-root/AppRun"
}
prepare_tool linuxdeploy.AppImage \
  https://github.com/linuxdeploy/linuxdeploy/releases/latest/download/linuxdeploy-x86_64.AppImage \
  "$WORK/linuxdeploy"
prepare_tool appimagetool.AppImage \
  https://github.com/AppImage/appimagetool/releases/latest/download/appimagetool-x86_64.AppImage \
  "$WORK/appimagetool"
LINUXDEPLOY="$WORK/linuxdeploy/squashfs-root"
APPIMAGETOOL="$WORK/appimagetool/squashfs-root"

# linuxdeploy bundles binutils 2.35, which cannot parse .relr.dyn sections
# (type 0x13) in current distro libraries and aborts the deploy. Prefer the
# host strip when present (idempotent).
if command -v strip >/dev/null 2>&1 && [ -e "$LINUXDEPLOY/usr/bin/strip" ]; then
  ln -sf "$(command -v strip)" "$LINUXDEPLOY/usr/bin/strip"
fi

APPDIR="$WORK/appdir"
mkdir -p "$APPDIR/usr/bin"
install -m 0755 "$PREFIX/target/release/desktop" "$APPDIR/usr/bin/exile-loom"
install -m 0755 "$PREFIX/target/release/demon-planner-mcp" "$APPDIR/usr/bin/demon-planner-mcp"

# Dataset + artwork: refresh in place (rsync --delete keeps restaging cheap).
# The dataset goes through the single allowlist (tools/data-allowlist.txt):
# only pinned runtime entries ship; local data/ backups never do (0.2
# package-bloat requirement from the coordination board).
stage_allowlisted_data() {
  local src="$1" dest="$2"
  local allowlist entry leaked
  allowlist="$(dirname "${BASH_SOURCE[0]}")/data-allowlist.txt"
  [ -f "$allowlist" ] || { echo "Missing data allowlist: $allowlist" >&2; return 1; }
  rm -rf "$dest"
  mkdir -p "$dest"
  while IFS= read -r entry || [ -n "$entry" ]; do
    case "$entry" in ''|'#'*) continue ;; esac
    [ -e "$src/$entry" ] || { echo "Allowlist entry missing in $src: $entry" >&2; return 1; }
    cp -a "$src/$entry" "$dest/$entry"
  done < "$allowlist"
  leaked=$(ls -A "$dest" | grep -vxF -f <(grep -vE '^[[:space:]]*(#|$)' "$allowlist") || true)
  [ -z "$leaked" ] || { echo "Non-allowlisted entries staged into $dest: $leaked" >&2; return 1; }
}

if command -v rsync >/dev/null 2>&1; then
  rsync -a --delete "$PREFIX/assets/" "$APPDIR/assets/"
else
  cp -a "$PREFIX/assets" "$APPDIR/"
fi
stage_allowlisted_data "$PREFIX/data" "$APPDIR/data"

cp "$ICON" "$APPDIR/io.github.demonmagus.Planner.svg"

cat > "$APPDIR/exile-loom.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=Exile Loom
Comment=Plan builds, inspect gear and manage loot filters offline
Exec=exile-loom
Icon=io.github.demonmagus.Planner
Terminal=false
Categories=Game;
EOF

cat > "$APPDIR/AppRun" <<'EOF'
#!/bin/sh
SELF=$(readlink -f "$0")
HERE=$(dirname "$SELF")
exec "$HERE/usr/bin/exile-loom" "$@"
EOF
chmod 0755 "$APPDIR/AppRun"

echo "Deploying GTK runtime libraries (linuxdeploy) ..."
"$LINUXDEPLOY/AppRun" --appdir "$APPDIR" 2>&1 | tail -2

# linuxdeploy's strip pass yields libraries that segfault this app at GTK
# startup (verified 2026-12-18: stripped bundle crashes inside the dynamic
# loader; unstripped host-identical copies run the full smoke green).
# Restore the unstripped originals for every collected library that has a
# host counterpart — the image stays self-contained either way.
echo "Restoring unstripped library originals ..."
restored=0
for f in "$APPDIR"/usr/lib/*.so*; do
  [ -e "$f" ] || continue
  host="/usr/lib/$(basename "$f")"
  if [ -e "$host" ]; then cp -L "$host" "$f" && restored=$((restored + 1)); fi
done
echo "  restored $restored of $(ls "$APPDIR"/usr/lib/*.so* 2>/dev/null | wc -l) libraries"

echo "Packing AppImage (appimagetool) ..."
# Do not truncate an existing release artifact if packing fails or is
# interrupted. Only a complete, executable image is promoted on the same
# destination filesystem.
mkdir -p "$(dirname -- "$OUT")"
OUTPUT_STAGE="$(mktemp -d "$(dirname -- "$OUT")/.appimage-output.XXXXXX")"
STAGED_OUT="$OUTPUT_STAGE/$(basename -- "$OUT")"
ARCH=x86_64 "$APPIMAGETOOL/AppRun" "$APPDIR" "$STAGED_OUT" 2>&1 | tail -2
[[ -s "$STAGED_OUT" && -f "$STAGED_OUT" && ! -L "$STAGED_OUT" ]]
chmod 0755 "$STAGED_OUT"
mv -T -- "$STAGED_OUT" "$OUT"

echo
echo "AppImage: $OUT"
du -h "$OUT" | cut -f1
sha256sum "$OUT" | cut -d' ' -f1
echo "Test with: $OUT --smoke"
echo "Install via shelly (AppImage > Lokale installieren) or run directly."