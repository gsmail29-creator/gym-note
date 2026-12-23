# GymNote systemd --user services

Run from `/home/gaurav/gym-note`.

## One-time setup

```bash
# Stop manually started backend + tunnel (if still running)
kill "$(cat /tmp/gym-note-backend.pid)" "$(cat /tmp/gym-note-tunnel.pid)" 2>/dev/null || true

# Install and start systemd user services
./scripts/install-systemd-user.sh

# Optional: keep services running after logout/reboot
loginctl enable-linger "$USER"
```

## Status and logs

```bash
# Check status
systemctl --user status gymnote-backend gymnote-tunnel

# Watch logs
journalctl --user -u gymnote-backend -f
journalctl --user -u gymnote-tunnel -f

# Get the new tunnel URL
journalctl --user -u gymnote-tunnel --no-pager | grep -oE 'https://[a-zA-Z0-9.-]+trycloudflare\.com' | tail -1
```

## Rebuild and restart backend only (tunnel untouched)

```bash
./scripts/restart-server.sh
```
