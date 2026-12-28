#!/usr/bin/env bash
# Runs ON ACE: pull the latest from GitHub, build, restart.
# Never edit code on ace - change it on the Mac, push, then run ./deploy.sh.
set -euo pipefail
cd "$(dirname "$0")/.."
source "$HOME/.cargo/env"

git fetch -q origin
git reset -q --hard origin/main
echo "-- at $(git log --oneline -1)"

echo "-- building server"
cargo build --release -q

echo "-- building app"
(cd web && npm ci --silent --no-audit --no-fund && npm run build --silent >/dev/null)

unit="$HOME/.config/systemd/user/biglight.service"
mkdir -p "$(dirname "$unit")"
if ! cmp -s deploy/biglight.service "$unit"; then
  cp deploy/biglight.service "$unit"
  systemctl --user daemon-reload
  systemctl --user enable -q biglight
fi
mkdir -p "$HOME/.local/bin"
ln -sf "$PWD/deploy/screen.sh" "$HOME/.local/bin/biglight-screen"
systemctl --user restart biglight
sleep 1
systemctl --user is-active biglight >/dev/null && echo "-- running: http://$(hostname).local  (http://$(hostname -I | cut -d' ' -f1))"
