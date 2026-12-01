# syntax=docker/dockerfile:1
# Release image: pack a pre-built static binary named `lprobe` from build context.
# CI builds linux/amd64 and linux/arm64 binaries first, then packs each arch image.
# Actions artifacts may drop +x; force mode here before scratch.
FROM alpine:3.21 AS perms
COPY lprobe /lprobe
RUN chmod 0755 /lprobe

FROM scratch
COPY --from=perms /lprobe /lprobe
ENTRYPOINT ["/lprobe"]
