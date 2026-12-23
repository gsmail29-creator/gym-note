#!/usr/bin/env bash
# Print the current Cloudflare quick tunnel URL.
set -euo pipefail

find_url() {
  grep -oE 'https://[a-zA-Z0-9.-]+trycloudflare\.com' | tail -1 || true
}

url="$(journalctl --user -u gymnote-tunnel --no-pager 2>/dev/null | find_url)"

if [[ -z "$url" && -f /tmp/gym-note-tunnel.log ]]; then
  url="$(find_url < /tmp/gym-note-tunnel.log)"
fi

if [[ -z "$url" ]]; then
  echo "No tunnel URL found. Is gymnote-tunnel.service running?" >&2
  exit 1
fi

echo "$url"
