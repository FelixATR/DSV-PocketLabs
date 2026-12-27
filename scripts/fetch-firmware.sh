#!/usr/bin/env bash
set -euo pipefail

DEST_DIR="${DSV_FIRMWARE_DIR:-$HOME/.local/share/dsv-pocketlabs/firmware}"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
LOCAL_REF_DIR="$REPO_ROOT/reference/DSView/DSView/res"
UPSTREAM_BASE="https://raw.githubusercontent.com/DreamSourceLab/DSView/master/DSView/res"

declare -A FILES=(
  ["DSLogicU3Pro16.bin"]="0ae5a6e52eb9d6db27c3591d3d0df5c34c48c8509d25c65c6ea1f008f622a56e"
  ["DSCopeU3P100.bin"]="13fb46a1315b48948fac24df27e6de9330fa1add3182c41a3c1dccff49b4a76a"
)

mkdir -p "$DEST_DIR"

for name in "${!FILES[@]}"; do
  expected="${FILES[$name]}"
  target="$DEST_DIR/$name"

  if [[ -f "$target" ]] && [[ "$(sha256sum "$target" | awk '{print $1}')" == "$expected" ]]; then
    echo "OK (cached): $target"
    continue
  fi

  if [[ -f "$LOCAL_REF_DIR/$name" ]]; then
    echo "Copying $name from local reference clone..."
    cp "$LOCAL_REF_DIR/$name" "$target"
  else
    echo "Downloading $name from DreamSourceLab/DSView..."
    curl -fsSL "$UPSTREAM_BASE/$name" -o "$target"
  fi

  actual="$(sha256sum "$target" | awk '{print $1}')"
  if [[ "$actual" != "$expected" ]]; then
    rm -f "$target"
    echo "ERROR: SHA-256 mismatch for $name (got $actual, expected $expected)" >&2
    exit 1
  fi
  echo "Verified: $target"
done

# Preserve DreamSourceLab's MIT notice for the bitstream files
if [[ -f "$LOCAL_REF_DIR/license.txt" ]]; then
  cp "$LOCAL_REF_DIR/license.txt" "$DEST_DIR/license.txt"
else
  curl -fsSL "$UPSTREAM_BASE/license.txt" -o "$DEST_DIR/license.txt" || true
fi

echo "Firmware ready in $DEST_DIR"
