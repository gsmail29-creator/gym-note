#!/usr/bin/env bash
# From the laptop: build web, copy source + prebuilt dist (+ optional DB/uploads)
# to the host over SSH, then run setup-gymnote-host.sh there.
# Usage: scripts/deploy-to-vm.sh user@host [--with-data]
set -euo pipefail
cd "$(dirname "$0")/.."

TARGET="${1:-}"
WITH_DATA="${2:-}"
if [[ -z "$TARGET" ]]; then
  echo "Usage: scripts/deploy-to-vm.sh user@host [--with-data]" >&2
  exit 1
fi
REMOTE_DIR="${GYMNOTE_REMOTE_DIR:-gymnote-deploy}"

echo "Building frontend..."
npm --prefix web run build

echo "Copying source to $TARGET:~/$REMOTE_DIR ..."
tar czf - \
  --exclude='./target' \
  --exclude='./web/node_modules' \
  --exclude='./.git' \
  --exclude='./gym-note.db' \
  --exclude='./gym-note.db-shm' \
  --exclude='./gym-note.db-wal' \
  --exclude='./uploads' \
  src Cargo.toml Cargo.lock web/dist scripts \
  | ssh "$TARGET" "rm -rf ~/$REMOTE_DIR && mkdir -p ~/$REMOTE_DIR && tar xzf - -C ~/$REMOTE_DIR"

if [[ "$WITH_DATA" == "--with-data" ]]; then
  echo "Copying database + uploads (seed-only; existing VM data is kept)..."
  tar czf - gym-note.db uploads \
    | ssh "$TARGET" "tar xzf - -C ~/$REMOTE_DIR"
fi

ssh -t "$TARGET" "sudo bash ~/$REMOTE_DIR/scripts/setup-gymnote-host.sh"
