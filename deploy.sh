#!/usr/bin/env bash
# Run on the Mac: push what's committed, then have ace pull, build and restart.
set -euo pipefail
cd "$(dirname "$0")"
HOST="${BIGLIGHT_HOST:-192.168.0.52}"

if [ -n "$(git status --porcelain)" ]; then
  echo "Uncommitted changes - commit them first so ace runs exactly what's in git." >&2
  exit 1
fi
git push -q origin main
ssh "$HOST" 'test -d ~/biglight || git clone -q https://github.com/dylannz/biglight.git ~/biglight; ~/biglight/deploy/update.sh'
