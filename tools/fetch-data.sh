#!/usr/bin/env bash
# Stage the runtime dataset for a source checkout, so a clean clone becomes a
# fully working app: fetch-data.sh -> cargo build -> cargo run.
#
# The dataset (hash-pinned catalog modules + passive layouts) is a build
# product (see docs/DATA_CONTRACTS.md) distributed as a checksum-verified
# release asset, not through git.
#
# Usage:
#   ./tools/fetch-data.sh <url-or-local-path> [--force]
#
#   <url-or-local-path>  the exile-loom-data.tar.zst asset URL (or a local
#                        copy). The matching .sha256 file is fetched next to
#                        it (URL) or looked up beside the local copy.
#   --force              replace an existing data/ directory (it is moved
#                        aside as data.prev-<timestamp>, never deleted).
#
# The SHA-256 is verified BEFORE anything is extracted; a mismatch aborts
# with the dataset untouched.
set -euo pipefail
cd "$(dirname "$0")/.."

FORCE=0
SRC=""
for arg in "$@"; do
  case "$arg" in
    --force) FORCE=1 ;;
    *) SRC="$arg" ;;
  esac
done
if [ -z "$SRC" ]; then
  echo "usage: $0 <url-or-local-path> [--force]" >&2
  exit 2
fi

if [ -e data ]; then
  if [ "$FORCE" -ne 1 ]; then
    echo "data/ already exists — refusing to touch it. Use --force to move it aside." >&2
    exit 1
  fi
  PREV="data.prev-$(date +%Y%m%d%H%M%S)"
  mv data "$PREV"
  echo "Existing data/ moved aside to $PREV"
fi

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
PAYLOAD="$TMP/exile-loom-data.tar.zst"

case "$SRC" in
  http://*|https://*)
    echo "Downloading $SRC"
    curl -fL --retry 2 -o "$PAYLOAD" "$SRC"
    SUMS="${SRC}.sha256"
    curl -fL --retry 2 -o "$TMP/SHA256SUMS" "$SUMS" || {
      echo "Could not fetch the checksum file $SUMS — aborting (dataset untouched)." >&2
      exit 1
    }
    ;;
  *)
    [ -f "$SRC" ] || { echo "No such file: $SRC" >&2; exit 1; }
    cp "$SRC" "$PAYLOAD"
    if [ -f "${SRC}.sha256" ]; then
      cp "${SRC}.sha256" "$TMP/SHA256SUMS"
    elif [ -f "$(dirname "$SRC")/exile-loom-data.tar.zst.sha256" ]; then
      cp "$(dirname "$SRC")/exile-loom-data.tar.zst.sha256" "$TMP/SHA256SUMS"
    else
      echo "No .sha256 checksum file found next to the payload — refusing to extract unchecked." >&2
      exit 1
    fi
    ;;
esac

# Verify before extracting. The sums file may name the asset with any path
# prefix; check against the payload's actual name.
ACTUAL=$(sha256sum "$PAYLOAD" | cut -d' ' -f1)
EXPECTED=$(awk '{print $1}' "$TMP/SHA256SUMS" | head -1)
if [ "$ACTUAL" != "$EXPECTED" ]; then
  echo "SHA-256 MISMATCH — aborting, dataset untouched." >&2
  echo "  expected: $EXPECTED" >&2
  echo "  actual:   $ACTUAL" >&2
  exit 1
fi
echo "SHA-256 verified: $ACTUAL"

mkdir -p "$TMP/extract"
tar --use-compress-program=unzstd -xf "$PAYLOAD" -C "$TMP/extract"

if [ ! -d "$TMP/extract/data" ]; then
  echo "Archive does not contain a top-level data/ directory — aborting." >&2
  exit 1
fi

mv "$TMP/extract/data" ./data
trap - EXIT
rm -rf "$TMP"

MODULES=$(find data -name '*.sqlite' | wc -l)
echo "Dataset staged: data/ ($MODULES SQLite modules)."
echo "Build and run with: cargo build --locked -p desktop && cargo run --locked -p desktop"