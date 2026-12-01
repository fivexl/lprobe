# syntax=docker/dockerfile:1
# Release image: copy a pre-built static binary named `lprobe` from build context.
# CI builds linux/amd64 and linux/arm64 binaries first, then packs each arch image.
FROM scratch
COPY lprobe /lprobe
ENTRYPOINT ["/lprobe"]
