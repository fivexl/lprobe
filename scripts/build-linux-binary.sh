#!/usr/bin/env bash
# Build a static musl linux binary via Docker (matches release image contents).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PLATFORM="${1:?usage: $0 linux/amd64|linux/arm64}"
OUT="${2:?usage: $0 <platform> <output-path>}"

tmpdir="$(mktemp -d)"
cleanup() { rm -rf "$tmpdir"; }
trap cleanup EXIT

docker buildx build \
  --platform "$PLATFORM" \
  --file "$ROOT/Dockerfile.source" \
  --target build \
  --output "type=local,dest=$tmpdir" \
  "$ROOT"

# build stage exports whole FS; binary is at /lprobe
src="$tmpdir/lprobe"
if [[ ! -f "$src" ]]; then
  src="$(find "$tmpdir" -type f -name lprobe | head -n1)"
fi
test -f "$src"
mkdir -p "$(dirname "$OUT")"
cp "$src" "$OUT"
chmod +x "$OUT"
echo "wrote $OUT ($(wc -c < "$OUT") bytes) for $PLATFORM"
