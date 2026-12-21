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
OUT="${2:-$ROOT/dist/ExileLoom-x86_64.AppImage}"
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

mkdir -p "$TOOLS" "$ROOT/dist"
fetch() { # $1 filename, $2 url
  local f="$TOOLS/$1"
  [ -x "$f" ] && return 0
  echo "Fetching $1 ..."
  curl -sL --fail -o "$f.tmp" "$2" && chmod +x "$f.tmp" && mv "$f.tmp" "$f"
}

# Verify the tool binaries against the repo pin file — cached or freshly
# fetched. A mismatch means upstream "latest" moved (or the cache was
# altered): fail loudly, review, then update the pin deliberately.
PIN="$ROOT/tools/appimage-tools.sha256"
verify_tool() { # $1 = tool filename under $TOOLS
  local f="$TOOLS/$1" want got
  { [ -f "$f" ] && [ -f "$PIN" ]; } || return 0
  want=$(awk -v k="$1" '$2 == k { print $1 }' "$PIN")
  [ -n "$want" ] || return 0
  got=$(sha256sum "$f" | cut -d' ' -f1)
  if [ "$got" = "$want" ]; then
    echo "  $1: pinned checksum OK"
    return 0
  fi
  echo "Checksum mismatch for $1:" >&2
  echo "  pinned: $want" >&2
  echo "  found:  $got" >&2
  echo "Upstream 'latest' moved or the cache was altered. Review the upstream" >&2
  echo "release, then update tools/appimage-tools.sha256 deliberately." >&2
  exit 1
}
verify_tool linuxdeploy.AppImage
verify_tool appimagetool.AppImage
if [ ! -x "$TOOLS/linuxdeploy-sq/AppRun" ]; then
  fetch linuxdeploy.AppImage \
    https://github.com/linuxdeploy/linuxdeploy/releases/latest/download/linuxdeploy-x86_64.AppImage
  (cd "$TOOLS" && ./linuxdeploy.AppImage --appimage-extract >/dev/null \
    && mv -f squashfs-root linuxdeploy-sq)
fi
if [ ! -x "$TOOLS/appimagetool-sq/AppRun" ]; then
  fetch appimagetool.AppImage \
    https://github.com/AppImage/appimagetool/releases/latest/download/appimagetool-x86_64.AppImage
  (cd "$TOOLS" && ./appimagetool.AppImage --appimage-extract >/dev/null \
    && mv -f squashfs-root appimagetool-sq)
fi

# linuxdeploy bundles binutils 2.35, which cannot parse .relr.dyn sections
# (type 0x13) in current distro libraries and aborts the deploy. Prefer the
# host strip when present (idempotent).
if command -v strip >/dev/null 2>&1 && [ -e "$TOOLS/linuxdeploy-sq/usr/bin/strip" ]; then
  ln -sf "$(command -v strip)" "$TOOLS/linuxdeploy-sq/usr/bin/strip"
fi

APPDIR="$ROOT/dist/appdir"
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
"$TOOLS/linuxdeploy-sq/AppRun" --appdir "$APPDIR" 2>&1 | tail -2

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
ARCH=x86_64 "$TOOLS/appimagetool-sq/AppRun" "$APPDIR" "$OUT" 2>&1 | tail -2
chmod 0755 "$OUT"

echo
echo "AppImage: $OUT"
du -h "$OUT" | cut -f1
sha256sum "$OUT" | cut -d' ' -f1
echo "Test with: $OUT --smoke"
echo "Install via shelly (AppImage > Lokale installieren) or run directly."