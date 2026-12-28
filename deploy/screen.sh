#!/usr/bin/env bash
# Runs ON ACE, at its own keyboard: fill the monitor with biglight.
#   biglight-screen            what the lights are doing, to look at (Alt+Esc to leave)
#   biglight-screen controls   the control screen, to use with a mouse or touch screen
#   biglight-screen stop       close it, from anywhere (ssh too)
set -euo pipefail
url="${BIGLIGHT_URL:-http://localhost}"

if [ "${1:-}" = stop ]; then
  pkill -u "$USER" -x cage && echo "Closed." || echo "It isn't open."
  exit 0
fi
case "${1:-display}" in
  display) page=/display ;;
  controls) page=/ ;;
  *)
    echo "Use: biglight-screen [display|controls|stop]"
    exit 1
    ;;
esac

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
  --noerrdialogs --disable-session-crashed-bubble "$url$page"
