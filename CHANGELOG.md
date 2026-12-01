# Changelog

## 0.4.0
- Restore **gRPC** health checks (`grpc.health.v1.Health/Check`) with in-tree HTTP/2 + protobuf framing
- Restore **TLS** for HTTP and gRPC via `rustls` (`-tls`, `-tls-no-verify`, CA/mTLS/SNI flags)
- Direct deps limited to: `rustls`, `rustls-pemfile`, `webpki-roots`, `hpack`
- Still unsupported (explicit error): `-alts`, `-spiffe`, `-gzip`

## 0.3.0
- Rewrite in Rust (HTTP loopback probes)
- CI/CD: GitHub Release binaries, multi-arch `ghcr.io/fivexl/lprobe` images, checksums, cosign, SBOM + provenance

## 0.2.x
- Prior Go releases (see git history)
