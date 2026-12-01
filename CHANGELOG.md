# Changelog

## 0.3.0
- Rewrite in Rust with zero crate dependencies (stdlib HTTP/1.1 client)
- Scope: HTTP loopback probes as used by `examples/` (`-mode=http`, `-port`, `-endpoint`, plus HTTP helpers)
- Dropped gRPC / TLS / SPIFFE / ALTS (required third-party crates; not used in examples)
- CI/CD: GitHub Release binaries (linux/darwin/windows × amd64/arm64), `ghcr.io/fivexl/lprobe` multi-arch images (`*-amd64` / `*-arm64v8` + manifests), checksums, cosign keyless sign, SBOM + provenance attestations

## 0.2.x
- Prior Go releases (see git history)

## Earlier
- container images with lprobe inside. ghcr.io as registry.
- http mode
- grpc mode
