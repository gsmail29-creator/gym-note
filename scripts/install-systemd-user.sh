#!/usr/bin/env bash
# Install and start the GymNote systemd --user services.
set -euo pipefail

cd "$(dirname "$0")/.."
UNIT_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
mkdir -p "$UNIT_DIR"

for unit in gymnote-backend.service gymnote-tunnel.service; do
  ln -sf "$(pwd)/scripts/systemd/$unit" "$UNIT_DIR/$unit"
done

systemctl --user daemon-reload
systemctl --user enable --now gymnote-backend.service
systemctl --user enable --now gymnote-tunnel.service

echo
echo "Services installed. Useful commands:"
echo "  systemctl --user status gymnote-backend gymnote-tunnel"
echo "  journalctl --user -u gymnote-backend -f"
echo "  journalctl --user -u gymnote-tunnel -f"
echo
echo "Tunnel URL (from logs):"
echo "  journalctl --user -u gymnote-tunnel --no-pager | grep -oE 'https://[a-zA-Z0-9.-]+trycloudflare\\.com' | tail -1"
