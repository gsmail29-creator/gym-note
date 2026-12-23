#!/usr/bin/env bash
# Rebuild the Rust backend and restart only the backend service.
# The Cloudflare tunnel (gymnote-tunnel.service) is left untouched.
set -euo pipefail

cd "$(dirname "$0")/.."

echo "Building backend..."
cargo build

echo "Restarting gymnote-backend.service (tunnel untouched)..."
systemctl --user restart gymnote-backend.service
systemctl --user --no-pager --lines=15 status gymnote-backend.service || true
