#!/usr/bin/env bash
# Provision/maintain a GymNote host on Ubuntu (x86_64 or ARM; bare metal or VM).
# Run from a synced copy of this repo: sudo bash scripts/setup-gymnote-host.sh
# Optional env:
#   TS_AUTHKEY         Tailscale auth key; if set, installs Tailscale and joins the tailnet
#   TS_HOSTNAME        Tailscale hostname (default: gymnote)
#   GYMNOTE_IDLE_GUARD Set to 0 to skip the Oracle idle-reclamation guard timer (default: 1)
set -euo pipefail

if [[ "${EUID:-$(id -u)}" -ne 0 ]]; then
  echo "Run with sudo: sudo bash $0" >&2
  exit 1
fi

SRC_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_DIR="${GYMNOTE_DIR:-/opt/gymnote}"
SERVICE_USER="gymnote"

export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y --no-install-recommends \
  build-essential ca-certificates curl sqlite3 openssl python3

if [[ ! -f "$SRC_DIR/web/dist/index.html" ]]; then
  echo "web/dist is missing. Build it on your laptop first (npm --prefix web run build)." >&2
  exit 1
fi

export RUSTUP_HOME=/opt/rust/rustup
export CARGO_HOME=/opt/rust/cargo
if ! command -v cargo >/dev/null 2>&1 && [[ ! -x "$CARGO_HOME/bin/cargo" ]]; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs \
    | sh -s -- -y --profile minimal --no-modify-path
fi
export PATH="$CARGO_HOME/bin:$PATH"

echo "Building Rust backend (release, native $(uname -m))..."
(cd "$SRC_DIR" && cargo build --release)
BIN="$SRC_DIR/target/release/gym_note"

id -u "$SERVICE_USER" >/dev/null 2>&1 \
  || useradd --system --home-dir "$APP_DIR" --shell /usr/sbin/nologin "$SERVICE_USER"

install -d -o root -g root -m755 "$APP_DIR" "$APP_DIR/web" "$APP_DIR/scripts"
install -d -o "$SERVICE_USER" -g "$SERVICE_USER" -m750 \
  "$APP_DIR/data" "$APP_DIR/backups" \
  "$APP_DIR/uploads" "$APP_DIR/uploads/exercises" "$APP_DIR/uploads/videos" "$APP_DIR/uploads/photos"

install -m755 "$BIN" "$APP_DIR/gym_note"
rm -rf "$APP_DIR/web/dist"
cp -a "$SRC_DIR/web/dist" "$APP_DIR/web/dist"
chown -R root:root "$APP_DIR/web"
chmod -R a+rX "$APP_DIR/web"

install -m755 "$SRC_DIR/scripts/backup-gymnote.sh" "$APP_DIR/scripts/backup-gymnote.sh"
install -m755 "$SRC_DIR/scripts/idle-guard-gymnote.sh" "$APP_DIR/scripts/idle-guard-gymnote.sh"

if [[ ! -f "$APP_DIR/data/gym-note.db" && -f "$SRC_DIR/gym-note.db" ]]; then
  install -o "$SERVICE_USER" -g "$SERVICE_USER" -m640 "$SRC_DIR/gym-note.db" "$APP_DIR/data/gym-note.db"
fi
if [[ -d "$SRC_DIR/uploads" ]]; then
  cp -a --no-clobber "$SRC_DIR/uploads/." "$APP_DIR/uploads/" 2>/dev/null || true
  chown -R "$SERVICE_USER:$SERVICE_USER" "$APP_DIR/uploads"
fi

UNIT_DIR=/etc/systemd/system
ENABLE_IDLE_GUARD="${GYMNOTE_IDLE_GUARD:-1}"
UNITS=(gymnote.service gymnote-backup.service gymnote-backup.timer)
if [[ "$ENABLE_IDLE_GUARD" != "0" ]]; then
  UNITS+=(gymnote-idle-guard.service gymnote-idle-guard.timer)
fi
for unit in "${UNITS[@]}"; do
  install -m644 "$SRC_DIR/scripts/systemd/$unit" "$UNIT_DIR/$unit"
done

if [[ ! -f /etc/gymnote-backup.env ]]; then
  cat > /etc/gymnote-backup.env <<'ENV'
# GymNote backup settings (read as root by systemd; service runs as gymnote)
# GYMNOTE_BACKUP_PASSPHRASE=choose-a-long-passphrase
# GYMNOTE_RCLONE_REMOTE=r2:gymnote-backups
# GYMNOTE_BACKUP_RETAIN_DAYS=14
ENV
  chmod 600 /etc/gymnote-backup.env
fi
if [[ ! -f /etc/gymnote-idle-guard.env ]]; then
  cat > /etc/gymnote-idle-guard.env <<'ENV'
# Oracle idle-reclamation guard burst settings
GYMNOTE_IDLE_DURATION_SEC=180
GYMNOTE_IDLE_MEM_MB=1024
ENV
  chmod 644 /etc/gymnote-idle-guard.env
fi

systemctl daemon-reload
ENABLE_UNITS=(gymnote.service gymnote-backup.timer)
if [[ "$ENABLE_IDLE_GUARD" != "0" ]]; then
  ENABLE_UNITS+=(gymnote-idle-guard.timer)
fi
systemctl enable --now "${ENABLE_UNITS[@]}"

if [[ -n "${TS_AUTHKEY:-}" ]]; then
  if ! command -v tailscale >/dev/null 2>&1; then
    curl -fsSL https://tailscale.com/install.sh | sh
  fi
  tailscale up --authkey "$TS_AUTHKEY" --hostname "${TS_HOSTNAME:-gymnote}"
  tailscale funnel --bg 3000 || tailscale funnel 3000 on || true
fi

sleep 2
echo
echo "Health: $(curl -fsS --max-time 5 http://127.0.0.1:3000/api/health || echo 'not responding yet')"
echo
echo "Next:"
echo "  1. Join Tailscale (if not done):   sudo tailscale up"
echo "  2. Expose publicly with Funnel:    sudo tailscale funnel --bg 3000"
echo "  3. Get the public URL:             tailscale funnel status"
echo "  4. Set backup passphrase/offsite in /etc/gymnote-backup.env"
echo "  5. Logs:                           journalctl -u gymnote -f"
