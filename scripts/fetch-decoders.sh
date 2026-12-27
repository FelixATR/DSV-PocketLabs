#!/usr/bin/env bash
set -euo pipefail

DEST_DIR="${DSV_DECODERS_DIR:-$HOME/.local/share/dsv-pocketlabs/decoders}"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
LOCAL_REF_DIR="$REPO_ROOT/reference/libsigrokdecode/decoders"
UPSTREAM_REPO="https://github.com/sigrokproject/libsigrokdecode.git"

UPDATE=0
if [[ "${1:-}" == "--update" ]]; then
  UPDATE=1
fi

if [[ "$UPDATE" -eq 0 && -d "$LOCAL_REF_DIR" ]]; then
  mkdir -p "$DEST_DIR"
  echo "Syncing upstream decoders from local reference clone..."
  cp -a "$LOCAL_REF_DIR/." "$DEST_DIR/"
  echo "Decoders ready in $DEST_DIR ($(find "$DEST_DIR" -maxdepth 2 -name pd.py | wc -l) decoders)"
  exit 0
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "Fetching latest upstream sigrokproject/libsigrokdecode..."
git clone --depth=1 "$UPSTREAM_REPO" "$TMP_DIR/libsigrokdecode"
mkdir -p "$DEST_DIR"
cp -a "$TMP_DIR/libsigrokdecode/decoders/." "$DEST_DIR/"
echo "Updated decoders in $DEST_DIR ($(find "$DEST_DIR" -maxdepth 2 -name pd.py | wc -l) decoders)"
