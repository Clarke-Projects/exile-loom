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

check_destination() {
  if [[ -L data || ( -e data && ! -d data ) ]]; then
    echo "data must be a real directory, not a symlink or another file type." >&2
    return 1
  fi
  if [[ -d data && "$FORCE" -ne 1 ]]; then
    echo "data/ already exists — refusing to touch it without --force." >&2
    return 1
  fi
}
check_destination

# Stage on the destination filesystem. No active data is changed until
# the payload checksum and extraction have both succeeded.
TMP=$(mktemp -d ./.exile-loom-data.XXXXXX)
trap 'rm -rf -- "$TMP"' EXIT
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

STAGED="$TMP/extract/data"
if [[ ! -d "$STAGED" || -L "$STAGED" ]]; then
  echo "Archive does not contain a real top-level data/ directory — aborting." >&2
  exit 1
fi

# Serialize promotion among invocations without a lock file that can be
# unlinked and recreated. Never move the active directory out of the way.
exec 9<.
flock -x 9
check_destination
if [[ -d data ]]; then
  # Linux renameat2 exchanges two existing directories atomically, on
  # distributions with or without a recent GNU mv. Never emulate this with
  # separate renames, which would expose a missing data/ on interruption.
  PREV=$(mktemp -d "./data.prev-$(date +%Y%m%d%H%M%S).XXXXXX")
  mv -T -- "$STAGED" "$PREV"
  if ! python3 - "$PREV" ./data <<'PY_SWAP'
import ctypes
import os
import sys

renameat2 = ctypes.CDLL(None, use_errno=True).renameat2
renameat2.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int, ctypes.c_char_p, ctypes.c_uint]
renameat2.restype = ctypes.c_int
at_fdcwd, rename_exchange = -100, 2
if renameat2(at_fdcwd, os.fsencode(sys.argv[1]), at_fdcwd, os.fsencode(sys.argv[2]), rename_exchange):
    errno = ctypes.get_errno()
    sys.exit(f"Dataset exchange failed: {os.strerror(errno)}")
PY_SWAP
  then
    echo "Could not atomically exchange directories; active data/ is unchanged." >&2
    echo "The staged replacement remains at $PREV." >&2
    exit 1
  fi
  echo "Previous data/ retained at $PREV"
else
  mv -T --no-clobber -- "$STAGED" ./data
  if [[ -d "$STAGED" ]]; then
    echo "data/ appeared while staging — refusing to replace it." >&2
    exit 1
  fi
fi

MODULES=$(find data -name '*.sqlite' | wc -l)
echo "Dataset staged: data/ ($MODULES SQLite modules)."
echo "Build and run with: cargo build --locked -p desktop && cargo run --locked -p desktop"
