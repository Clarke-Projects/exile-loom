#!/usr/bin/env bash
# Install Exile Loom from this source checkout into a user prefix.
#
# The desktop binary resolves its runtime dataset and artwork against the
# repository root recorded at compile time, and discovers the MCP server as
# a sibling binary. This installer therefore mirrors the repository's
# runtime layout inside the prefix — no app-code changes, no path hacks:
#
#   <prefix>/target/<profile>/desktop            (the app)
#   <prefix>/target/<profile>/demon-planner-mcp  (MCP server, sibling)
#   <prefix>/data/                               (runtime dataset)
#   <prefix>/assets/                             (runtime artwork)
#
# and registers the desktop entry (io.github.demonmagus.Planner) so the app
# appears in the application launcher (KRunner & friends) and REPLACES any
# earlier registration of the same id.
#
# Usage:
#   ./tools/install.sh [--prefix DIR] [--debug] [--no-desktop] [--no-fetch]
#
#   --prefix DIR   install location (default: $XDG_DATA_HOME/exile-loom or
#                  ~/.local/share/exile-loom)
#   --debug        install the debug profile (faster builds; for testing)
#   --no-desktop   skip the .desktop/icon registration
#   --no-fetch     refuse to download the dataset (fail if data/ is absent)
set -euo pipefail
cd -- "$(dirname -- "$(readlink -f -- "$0")")/.."
ROOT="$PWD"

PREFIX="${XDG_DATA_HOME:-$HOME/.local/share}/exile-loom"
PROFILE=release
DESKTOP=1
FETCH=1
while [ $# -gt 0 ]; do
  case "$1" in
    --prefix) PREFIX="$2"; shift ;;
    --debug) PROFILE=debug ;;
    --no-desktop) DESKTOP=0 ;;
    --no-fetch) FETCH=0 ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
  shift
done

# Desktop entries launch from an arbitrary working directory. Normalize the
# installation path, then encode the executable as one freedesktop Exec token.
if [[ -z "$PREFIX" ]]; then
  echo "The installation prefix cannot be empty." >&2
  exit 2
fi
PREFIX="$(realpath -ms -- "$PREFIX")"
desktop_exec_argument() {
  local value="$1" slash=$'\\' character
  # The launcher decodes key-file backslashes before unquoting Exec tokens.
  value=${value//"$slash"/"$slash$slash"}
  for character in '"' '$' $'\x60'; do
    value=${value//"$character"/"$slash$character"}
  done
  value=${value//"$slash"/"$slash$slash"}
  value=${value//%/%%}
  printf '"%s"' "$value"
}
if [[ "$DESKTOP" -eq 1 ]]; then
  if [[ "$PREFIX" == *"="* || "$PREFIX" == *$'\n'* || "$PREFIX" == *$'\r'* ]]; then
    echo "This folder cannot be used for a desktop entry. Choose a different --prefix or use --no-desktop." >&2
    exit 2
  fi
  desktop_exec="$(desktop_exec_argument "$PREFIX/target/$PROFILE/desktop")"
fi

APP_ID="io.github.demonmagus.Planner"
DATA_SEED="data/poe2-1.0.0.4-native-seed-v1"
DATA_URL="https://github.com/Clarke-Projects/exile-loom/releases/latest/download/exile-loom-data.tar.zst"

# 1. Dataset present (fetch the checksum-verified release asset if not).
if [ ! -d "$DATA_SEED" ]; then
  if [ "$FETCH" -ne 1 ]; then
    echo "data/ is missing and --no-fetch was given." >&2
    exit 1
  fi
  echo "Dataset missing — fetching it (checksum-verified)..."
  ./tools/fetch-data.sh "$DATA_URL"
fi
[ -d "$ROOT/data/layouts-73854d1d-v1" ] || { echo "data/ incomplete (layouts missing)." >&2; exit 1; }

# 2. Build both binaries — the app needs desktop AND the MCP server as a
#    sibling; building only -p desktop is the classic "MCP executable
#    missing" trap.
echo "Building ($PROFILE) desktop + demon-planner-mcp ..."
cargo build --locked --"$PROFILE" -p desktop -p demon-planner-mcp

BIN_DIR="$ROOT/target/$PROFILE"
[ -x "$BIN_DIR/desktop" ] || { echo "build produced no desktop binary" >&2; exit 1; }
[ -x "$BIN_DIR/demon-planner-mcp" ] || { echo "build produced no demon-planner-mcp binary" >&2; exit 1; }

# 3. Stage the mirrored runtime layout into the prefix.
echo "Staging into $PREFIX ..."
mkdir -p "$PREFIX/target/$PROFILE"
install -m 0755 "$BIN_DIR/desktop" "$PREFIX/target/$PROFILE/desktop"
install -m 0755 "$BIN_DIR/demon-planner-mcp" "$PREFIX/target/$PROFILE/demon-planner-mcp"
# Dataset + artwork: refresh only when missing or differing (rsync keeps
# re-installs cheap); fall back to cp when rsync is absent. The dataset
# goes through the single allowlist (tools/data-allowlist.txt) so local
# data/ backups (e.g. .pre-* folders) never enter the prefix — the 0.2
# package-bloat requirement from the coordination board.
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
  rsync -a --delete "$ROOT/assets/" "$PREFIX/assets/"
else
  rm -rf "$PREFIX/assets"
  cp -a "$ROOT/assets" "$PREFIX/assets"
fi
stage_allowlisted_data "$ROOT/data" "$PREFIX/data"

# 4. Verify the installed dataset without opening a display. The separate
#    --smoke mode also exercises the graphical pages, and is for release QA.
echo "Verifying installed app loads its dataset (--smoke) ..."
"$PREFIX/target/$PROFILE/desktop" --verify-data

# 5. Desktop entry + icon (replaces any earlier registration of APP_ID,
#    and clears the legacy AppImage menu duplicate — see below).
if [ "$DESKTOP" -eq 1 ]; then
  APPS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
  ICON_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/scalable/apps"
  mkdir -p "$APPS_DIR"
  # XDG keeps one menu entry per desktop-file id. Legacy AppImage installs
  # (e.g. via Shelly) may have left an extra "Exile Loom" entry under a
  # different id (exile-loom.desktop), producing indistinguishable
  # duplicates in the app starter next to the canonical entry. Remove that
  # known legacy registration so this install stays the single canonical
  # launcher. The AppImage binary itself is left untouched (Shelly manages
  # it); the guard only removes a file that actually references an AppImage.
  LEGACY_APPIMAGE_DESKTOP="$APPS_DIR/exile-loom.desktop"
  if [ -f "$LEGACY_APPIMAGE_DESKTOP" ] && grep -q "AppImage" "$LEGACY_APPIMAGE_DESKTOP" 2>/dev/null; then
    rm -f "$LEGACY_APPIMAGE_DESKTOP"
    echo "Removed legacy AppImage menu entry: $LEGACY_APPIMAGE_DESKTOP"
  fi
  # Prefer a repository icon; otherwise keep an already-installed one.
  REPO_ICON=$(find "$ROOT/assets" "$ROOT/docs" -name "${APP_ID}.svg" -print -quit 2>/dev/null || true)
  if [ -z "$REPO_ICON" ]; then
    REPO_ICON=$(find "$ROOT/assets" "$ROOT/docs" -name "*demonmagus*.svg" 2>/dev/null | head -1 || true)
  fi
  if [ -z "$REPO_ICON" ] && [ -f "$ROOT/assets/branding/planner.svg" ]; then
    # The bundle tooling's app icon (stage_linux_bundle.py uses the same file).
    REPO_ICON="$ROOT/assets/branding/planner.svg"
  fi
  if [ -n "$REPO_ICON" ]; then
    mkdir -p "$ICON_DIR"
    install -m 0644 "$REPO_ICON" "$ICON_DIR/${APP_ID}.svg"
  fi
  # A fixed executable lets Gio resolve it before expanding literal percent
  # escapes in the path argument. env then execs the exact path without a shell.
  cat > "$APPS_DIR/${APP_ID}.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Exile Loom
Comment=Plan builds, inspect gear and manage loot filters offline
Exec=/usr/bin/env -- $desktop_exec
Icon=${APP_ID}
Terminal=false
Categories=Game;
EOF
  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APPS_DIR" 2>/dev/null || true
  command -v kbuildsycoca6 >/dev/null 2>&1 && kbuildsycoca6 --noincremental >/dev/null 2>&1 || true
  echo "Desktop entry registered: $APPS_DIR/${APP_ID}.desktop"
fi

echo
echo "Installed: $PREFIX"
echo "  app:     $PREFIX/target/$PROFILE/desktop"
echo "  mcp:     $PREFIX/target/$PROFILE/demon-planner-mcp (found automatically as a sibling)"
echo "  dataset: $PREFIX/data"
echo "Launch from the application launcher (Exile Loom) or run the app path above."
echo "In-app: Options -> MCP Server -> Start server (the executable is no longer missing)."