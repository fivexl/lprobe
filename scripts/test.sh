#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"

cargo test
cargo build --release
BIN="$CARGO_TARGET_DIR/release/lprobe"

# Tiny loopback HTTP server (no docker required).
python3 - <<'PY' &
import http.server
import socketserver
import threading

class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b"ok")
    def log_message(self, *_args):
        pass

httpd = socketserver.TCPServer(("127.0.0.1", 18080), Handler)
threading.Thread(target=httpd.serve_forever, daemon=True).start()
open("/tmp/lprobe-test-ready", "w").write("1")
import time
time.sleep(60)
PY
SERVER_PID=$!
cleanup() {
  kill "$SERVER_PID" 2>/dev/null || true
  rm -f /tmp/lprobe-test-ready
}
trap cleanup EXIT

for _ in $(seq 1 50); do
  if [[ -f /tmp/lprobe-test-ready ]]; then
    break
  fi
  sleep 0.1
done

echo "### HTTP Check Test (examples/ style)"
"$BIN" -mode=http -port=18080 -endpoint=/ -http-codes=200-298,299 -v

echo "### FAIL HTTP Check Test"
set +e
"$BIN" -mode=http -port=7777 -endpoint=/ -v
rc=$?
set -e
if [[ "$rc" -eq 0 ]]; then
  echo "FAIL HTTP test failed (expected non-zero)"
  exit 1
fi

echo "### FAIL gRPC Check Test"
set +e
"$BIN" -mode=grpc -port=7777 -v
rc=$?
set -e
if [[ "$rc" -eq 0 ]]; then
  echo "FAIL gRPC test failed (expected non-zero)"
  exit 1
fi

echo "All good"
exit 0
