#!/usr/bin/env bash
# Keeps an Oracle Always Free VM from looking idle to Oracle's reclamation:
# health request + a burst of CPU and memory usage. Tunables live in
# /etc/gymnote-idle-guard.env:
#   GYMNOTE_IDLE_DURATION_SEC (default 180) - burst length; timer runs every 20 min
#   GYMNOTE_IDLE_MEM_MB       (default 1024) - memory to hold during the burst
#   GYM_NOTE_PORT             (default 3000)
set -euo pipefail

DURATION="${GYMNOTE_IDLE_DURATION_SEC:-180}"
MEM_MB="${GYMNOTE_IDLE_MEM_MB:-1024}"
PORT="${GYM_NOTE_PORT:-3000}"

curl -fsS --max-time 10 "http://127.0.0.1:${PORT}/api/health" >/dev/null || true

python3 - "$MEM_MB" "$DURATION" <<'PY' &
import sys, time
mb, sec = int(sys.argv[1]), int(sys.argv[2])
buf = bytearray(mb * 1024 * 1024)
for i in range(0, len(buf), 4096):
    buf[i] = 1
time.sleep(sec)
PY
mem_pid=$!

burn() {
  timeout "${DURATION}s" bash -c 'while :; do head -c 500000 /dev/urandom | sha256sum >/dev/null 2>&1 || true; done'
}
burn & w1=$!
burn & w2=$!

wait "$mem_pid" 2>/dev/null || true
wait "$w1" 2>/dev/null || true
wait "$w2" 2>/dev/null || true
echo "idle-guard: ${DURATION}s burst with ${MEM_MB}MB memory hold complete"
