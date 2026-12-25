#!/usr/bin/env bash
# ensure-fresh-install.sh — make the packaging scripts true one-command
# from-source paths: guarantee a staged install that is current with this
# checkout exists, building from source (tools/install.sh) when the staged
# binaries are missing OR older than any source file.
#
# Usage: ./tools/ensure-fresh-install.sh [PREFIX]
#   PREFIX  staged install to check/refresh (default: what tools/install.sh
#           produces — $XDG_DATA_HOME/exile-loom or ~/.local/share/exile-loom).
#
# Why the staleness check: a packaging script that silently bundles an older
# binary than the checkout is the classic "release does not match source"
# trap. Any source file newer than the staged binary => rebuild.
set -euo pipefail
cd -- "$(dirname -- "$(readlink -f -- "$0")")/.."
ROOT="$PWD"
PREFIX="${1:-${XDG_DATA_HOME:-$HOME/.local/share}/exile-loom}"
PROFILE=release
BIN="$PREFIX/target/$PROFILE/desktop"
MCP="$PREFIX/target/$PROFILE/demon-planner-mcp"

# Compare every runtime input against BOTH binaries, not just desktop. A
# fresh desktop paired with a stale MCP binary creates a split release.
# Limit the data walk to the pinned allowlist, never personal patch archives.
need=0
inputs=(crates Cargo.toml Cargo.lock .cargo assets tools/install.sh tools/data-allowlist.txt)
while IFS= read -r entry || [[ -n "$entry" ]]; do
  case "$entry" in ''|'#'*) continue ;; esac
  if [[ ! "$entry" =~ ^[[:alnum:]][[:alnum:]._-]*$ ]]; then
    echo "Invalid runtime data allowlist entry: $entry" >&2
    exit 1
  fi
  if [[ ! -d "$ROOT/data/$entry" || ! -d "$PREFIX/data/$entry" ]]; then
    need=1
  else
    inputs+=("data/$entry")
  fi
done < "$ROOT/tools/data-allowlist.txt"
if [[ ! -x "$BIN" || ! -x "$MCP" || ! -d "$PREFIX/assets" ]]; then
  need=1
fi
if [[ "$need" -eq 0 ]]; then
  newer=$(find "${inputs[@]}" -type f \( -newer "$BIN" -o -newer "$MCP" \) -print -quit)
  if [[ -n "$newer" ]]; then need=1; fi
fi

if [[ "$need" -eq 1 ]]; then
  echo "Staged runtime is missing or stale — building from source ..."
  # Staging a package is not installing a new application menu entry.
  ./tools/install.sh --prefix "$PREFIX" --no-desktop
fi
