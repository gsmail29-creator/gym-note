#!/usr/bin/env bash
# Deploy GymNote from this laptop to a remote Ubuntu host (e.g. the mini PC).
# Builds web dist locally, syncs source, builds the Rust backend on the host,
# installs the binary + web dist and restarts gymnote.service.
# Usage: scripts/deploy-to-minipc.sh user@host [--with-data] [--full]
#   --with-data  also copy a consistent snapshot of gym-note.db + uploads (first install)
#   --full       force full provisioning via setup-gymnote-host.sh
set -euo pipefail
cd "$(dirname "$0")/.."

TARGET="${1:-}"
if [[ -z "$TARGET" ]]; then
  echo "Usage: scripts/deploy-to-minipc.sh user@host [--with-data] [--full]" >&2
  exit 1
fi
shift || true
WITH_DATA=0
FORCE_FULL=0
for arg in "$@"; do
  case "$arg" in
    --with-data) WITH_DATA=1 ;;
    --full) FORCE_FULL=1 ;;
    *) echo "Unknown option: $arg" >&2; exit 1 ;;
  esac
done

REMOTE_DIR="${GYMNOTE_REMOTE_DIR:-gymnote-deploy}"

echo "Building frontend locally..."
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

if [[ "$WITH_DATA" == "1" ]]; then
  echo "Copying database snapshot + uploads..."
  TMP_DB="$(mktemp /tmp/gym-note-snapshot.XXXXXX.db)"
  trap 'rm -f "$TMP_DB"' EXIT
  if command -v sqlite3 >/dev/null 2>&1 && [[ -f gym-note.db ]]; then
    sqlite3 gym-note.db ".backup '$TMP_DB'"
  else
    cp gym-note.db "$TMP_DB"
  fi
  tar czf - -C "$(dirname "$TMP_DB")" "$(basename "$TMP_DB")" -C "$PWD" uploads \
    | ssh "$TARGET" "cd ~/$REMOTE_DIR && tar xzf - && mv -f \"$(basename "$TMP_DB")\" gym-note.db"
fi

IS_INSTALLED=0
if ssh "$TARGET" "test -x /opt/gymnote/gym_note"; then
  IS_INSTALLED=1
fi

if [[ "$FORCE_FULL" == "1" || "$IS_INSTALLED" == "0" ]]; then
  echo "Running full host setup on $TARGET ..."
  IDLE_GUARD="${GYMNOTE_IDLE_GUARD:-0}"
  TS_AUTHKEY_ENV=""
  if [[ -n "${TS_AUTHKEY:-}" ]]; then
    TS_AUTHKEY_ENV="TS_AUTHKEY=$TS_AUTHKEY TS_HOSTNAME=${TS_HOSTNAME:-gymnote}"
  fi
  ssh -t "$TARGET" "cd ~/$REMOTE_DIR && sudo env GYMNOTE_IDLE_GUARD=$IDLE_GUARD $TS_AUTHKEY_ENV bash scripts/setup-gymnote-host.sh"
else
  echo "Updating existing installation on $TARGET ..."
  ssh -t "$TARGET" "cd ~/$REMOTE_DIR && sudo env PATH=/opt/rust/cargo/bin:\$PATH RUSTUP_HOME=/opt/rust/rustup CARGO_HOME=/opt/rust/cargo bash -s" <<'REMOTE'
set -euo pipefail
cargo build --release
install -m755 target/release/gym_note /opt/gymnote/gym_note
rm -rf /opt/gymnote/web/dist
cp -a web/dist /opt/gymnote/web/dist
chown -R root:root /opt/gymnote/web
chmod -R a+rX /opt/gymnote/web
systemctl restart gymnote.service
sleep 2
systemctl is-active --quiet gymnote.service
echo -n "Health: "
curl -fsS --max-time 5 http://127.0.0.1:3000/api/health || echo "not responding yet"
echo
REMOTE
fi
