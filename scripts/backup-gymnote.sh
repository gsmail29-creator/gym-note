#!/usr/bin/env bash
# Nightly SQLite backup for a hosted GymNote install.
# Optional env (e.g. /etc/gymnote-backup.env):
#   GYMNOTE_BACKUP_PASSPHRASE  encrypt backup with AES-256 (openssl)
#   GYMNOTE_RCLONE_REMOTE      rclone destination (e.g. "r2:gymnote-backups")
#   GYMNOTE_BACKUP_RETAIN_DAYS local retention (default 14)
set -euo pipefail

APP_DIR="${GYMNOTE_DIR:-/opt/gymnote}"
DB="${GYMNOTE_DB:-$APP_DIR/data/gym-note.db}"
BACKUP_DIR="${GYMNOTE_BACKUP_DIR:-$APP_DIR/backups}"
RETAIN_DAYS="${GYMNOTE_BACKUP_RETAIN_DAYS:-14}"

mkdir -p "$BACKUP_DIR"
stamp="$(date -u +%Y%m%dT%H%M%SZ)"
tmp="$BACKUP_DIR/.gym-note-$stamp.db"
final="$BACKUP_DIR/gym-note-$stamp.db"

if command -v sqlite3 >/dev/null 2>&1; then
  sqlite3 "$DB" ".backup '$tmp'"
  check="$(sqlite3 "$tmp" 'PRAGMA integrity_check;' | head -1)"
  if [[ "$check" != "ok" ]]; then
    echo "backup integrity check failed: $check" >&2
    rm -f "$tmp"
    exit 1
  fi
else
  python3 - "$DB" "$tmp" <<'PY'
import sqlite3, sys
src = sqlite3.connect(sys.argv[1])
dst = sqlite3.connect(sys.argv[2])
with dst:
    src.backup(dst)
dst.close()
src.close()
PY
fi

if [[ -n "${GYMNOTE_BACKUP_PASSPHRASE:-}" ]]; then
  final="$final.enc"
  openssl enc -aes-256-cbc -pbkdf2 -salt -in "$tmp" -out "$final" -pass env:GYMNOTE_BACKUP_PASSPHRASE
  rm -f "$tmp"
else
  mv "$tmp" "$final"
fi

if [[ -n "${GYMNOTE_RCLONE_REMOTE:-}" ]] && command -v rclone >/dev/null 2>&1; then
  rclone copy "$final" "$GYMNOTE_RCLONE_REMOTE"
fi

find "$BACKUP_DIR" -maxdepth 1 -type f -name 'gym-note-*.db*' -mtime +"$RETAIN_DAYS" -delete
echo "Backup written: $final"
