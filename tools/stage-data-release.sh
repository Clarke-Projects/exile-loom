#!/usr/bin/env bash
# Stage the public dataset release asset from the local data/ directory.
#
# The runtime dataset (catalog modules + passive layouts) is a build product
# (see docs/DATA_CONTRACTS.md) and is gitignored; it ships to users as a
# checksum-verified release asset instead of living in git history.
#
# Output: dist/exile-loom-data.tar.zst + dist/exile-loom-data.tar.zst.sha256
# Upload BOTH files to the GitHub release (Clarke-Projects/exile-loom). The
# tarball carries a top-level data/ directory, so fetch-data.sh extracts it
# in place at the repository root.
set -euo pipefail
cd "$(dirname "$0")/.."

if [ ! -d data/poe2-1.0.0.4-native-seed-v1 ] || [ ! -d data/layouts-73854d1d-v1 ]; then
  echo "data/ (native seed + layouts) is not present — nothing to stage." >&2
  exit 1
fi

mkdir -p dist
OUT="dist/exile-loom-data.tar.zst"
rm -f "$OUT" "$OUT.sha256"

# Single allowlist (tools/data-allowlist.txt): only the pinned runtime
# entries enter the tarball; local data/ backups (e.g. .pre-* folders)
# stay local — the 0.2 package-bloat requirement from the board.
TAR_ENTRIES=()
while IFS= read -r entry || [ -n "$entry" ]; do
  case "$entry" in ''|'#'*) continue ;; esac
  [ -d "data/$entry" ] || { echo "Allowlist entry missing: data/$entry" >&2; exit 1; }
  TAR_ENTRIES+=("data/$entry")
done < tools/data-allowlist.txt

# -T0 uses all cores; the dataset compresses well (mostly SQLite pages).
tar --use-compress-program="zstd -T0" -cf "$OUT" "${TAR_ENTRIES[@]}"
( cd dist && sha256sum exile-loom-data.tar.zst > exile-loom-data.tar.zst.sha256 )

SIZE=$(du -h "$OUT" | cut -f1)
SHA=$(cat "$OUT.sha256" | cut -d' ' -f1)
echo "Staged: $OUT ($SIZE)"
echo "SHA-256: $SHA"
echo "Upload both $OUT and $OUT.sha256 to the release; the fixed filename is"
echo "what fetch-data.sh and the README's latest-download URL expect."