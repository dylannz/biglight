#!/usr/bin/env bash
# Runs ON ACE, at its own keyboard: fill the monitor with the control screen.
#   biglight-screen        show it (Alt+Esc to leave)
#   biglight-screen stop   close it, from anywhere (ssh too)
set -euo pipefail
url="${BIGLIGHT_URL:-http://localhost}"

if [ "${1:-}" = stop ]; then
  pkill -u "$USER" -x cage && echo "Closed." || echo "It isn't open."
  exit 0
fi

missing=()
command -v cage >/dev/null || missing+=("sudo apt install -y cage")
[ -x /snap/bin/chromium ] || missing+=("sudo snap install chromium")
if [ ${#missing[@]} -gt 0 ]; then
  echo "This needs a one-time install. Run:"
  printf '  %s\n' "${missing[@]}"
  exit 1
fi

case "$(tty || true)" in
  /dev/tty[0-9]*) ;;
  *)
    echo "Run this at ace's own keyboard: a remote login can't take over its monitor."
    exit 1
    ;;
esac

# Just switched on, the lights may still be starting.
for _ in $(seq 30); do
  curl -fs -o /dev/null "$url" && break
  sleep 1
done

exec cage -s -- /snap/bin/chromium --kiosk --ozone-platform=wayland --no-first-run \
  --noerrdialogs --disable-session-crashed-bubble "$url"
