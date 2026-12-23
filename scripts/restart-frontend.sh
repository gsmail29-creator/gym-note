#!/usr/bin/env bash
# Rebuild the frontend into web/dist.
# The backend serves web/dist from disk, so no backend restart or tunnel
# restart is required.
set -euo pipefail

cd "$(dirname "$0")/.."

npm --prefix web run build
