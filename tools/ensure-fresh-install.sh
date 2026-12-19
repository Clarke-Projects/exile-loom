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

need=0
if [ ! -x "$BIN" ] || [ ! -x "$MCP" ]; then
  echo "No current staged install at $PREFIX — building from source ..."
  need=1
elif [ -n "$(find crates Cargo.lock -type f -newer "$BIN" -print -quit 2>/dev/null)" ]; then
  echo "Staged binaries predate the source tree — rebuilding from source ..."
  need=1
fi

if [ "$need" -eq 1 ]; then
  ./tools/install.sh --prefix "$PREFIX"
fi
