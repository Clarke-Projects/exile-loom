#!/usr/bin/env bash
# make-flatpak-bundle.sh — build, install, and export the Exile Loom
# Flatpak bundle: a single .flatpak file for shelly's "Flatpak → Lokale
# installieren" flow or `flatpak install --user <file>`.
#
# Two pitfalls this script encodes so they don't get rediscovered:
#   1. `flatpak build-bundle` exports from an INSTALLED refspec — the app
#      must be installed first, or it fails with
#      "Refspec 'app/io.github.demonmagus.Planner/...' not found".
#   2. The repo path passed to build-bundle is ~/.local/share/flatpak/repo
#      (the directory that CONTAINS objects/), not ~/.local/share/flatpak.
#
# Prerequisite: a staged install (./tools/install.sh) — the bundle packages
# the prebuilt release binaries, dataset, and artwork from that layout.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_ID="io.github.demonmagus.Planner"
VERSION="0.1.0" # keep in sync with the metainfo <release version="...">
ARCH="$(uname -m)"
OUT_DIR="${HERE}/dist"
BUNDLE="${OUT_DIR}/ExileLoom-${VERSION}-${ARCH}.flatpak"

command -v flatpak >/dev/null || { echo "flatpak is required." >&2; exit 1; }
command -v flatpak-builder >/dev/null || {
  echo "flatpak-builder is required (e.g. sudo pacman -S flatpak-builder)." >&2
  exit 1
}

# 1. Stage binaries + dataset + artwork + desktop/metainfo/icon.
bash "${HERE}/tools/stage-flatpak-files.sh"

# 2. Build and install into the user prefix. A TMPDIR on a roomy partition
#    keeps the (multi-GB) build off small system partitions.
TMPDIR="${TMPDIR:-${XDG_CACHE_HOME:-$HOME/.cache}}" \
  flatpak-builder --user --install --force-clean \
    "${HERE}/flatpak/build-dir" \
    "${HERE}/flatpak/${APP_ID}.yml"

# 3. Export the bundle from the installed refspec.
mkdir -p "${OUT_DIR}"
flatpak build-bundle "${HOME}/.local/share/flatpak/repo" \
  "${BUNDLE}" "${APP_ID}"

sha256sum "${BUNDLE}"
echo "Bundle ready: ${BUNDLE}"
echo "Install it with: flatpak install --user ${BUNDLE}"
