#!/usr/bin/env bash
set -euo pipefail

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN="$DIR/melody"
if [ ! -f "$BIN" ]; then
  BIN="$DIR/../target/release/melody"
fi

if [ ! -f "$BIN" ]; then
  echo "[ERROR] melody binary not found. Run: cargo build --release" >&2
  exit 1
fi

chmod +x "$BIN"
echo "Starting Melody on http://127.0.0.1:${MELODY_PORT:-7788}"

# 尝试打开浏览器（macOS / Linux）
if command -v open >/dev/null 2>&1; then
  (sleep 2; open "http://127.0.0.1:${MELODY_PORT:-7788}") &
elif command -v xdg-open >/dev/null 2>&1; then
  (sleep 2; xdg-open "http://127.0.0.1:${MELODY_PORT:-7788}") &
fi

exec "$BIN"
