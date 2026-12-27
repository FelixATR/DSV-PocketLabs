#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

if [[ ! -d "$REPO_ROOT/frontend/dist" ]]; then
  echo "Building frontend bundle..."
  npm run build --prefix "$REPO_ROOT/frontend"
fi

echo "Starting DSV-PocketLabs backend on http://${DSV_HOST:-0.0.0.0}:${DSV_PORT:-8765}"
exec cargo run --manifest-path "$REPO_ROOT/backend/Cargo.toml" --offline
