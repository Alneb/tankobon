#!/usr/bin/env bash
# The walk (walk.py) on the emulator that runs, with a server from its published image and a library made for it.
# Usage: run.sh <apk> <folder for the pictures> [eink]
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d)
mkdir -p "$tmp/library" "$tmp/data"
"$here/library.sh" "$tmp/library"
chmod -R a+rwX "$tmp"
docker run -d --name walk -p 4567:4567 -v "$tmp/data:/data" -v "$tmp/library:/library" "${IMAGE:-ghcr.io/alneb/tankobon:latest}" > /dev/null
for _ in $(seq 60); do curl -sf localhost:4567/api/library | grep -q Tower && break; sleep 1; done
curl -sf localhost:4567/api/library | head -c 600; echo
adb install -r "$1" > /dev/null
python3 "$here/walk.py" http://10.0.2.2:4567 "$2" "${3:-}" || { docker logs walk 2>&1 | tail -30; adb logcat -d -t 2000 | grep -E 'AndroidRuntime|tankobon' | tail -40; exit 1; }
