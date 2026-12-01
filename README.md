[![FivexL](https://releases.fivexl.io/like-this-repo-banner.png)](https://fivexl.io/#email-subscription)

### Want practical AWS infrastructure insights?

👉 [Subscribe to our newsletter](https://fivexl.io/#email-subscription) to get:

- Real stories from real AWS projects  
- No-nonsense DevOps tactics  
- Cost, security & compliance patterns that actually work  
- Expert guidance from engineers in the field

=========================================================================

# Why LProbe?
A command-line tool to perform Local Health Check Probes inside Container Images (ECS, Docker, Kubernetes). When your container gets breached, the intruder/attacker can use tools like wget or curl to download more tools for further exploitation and lateral movement within your system. Thus we developed LProbe as wget/curl replacement for hardened and secure container images.

Implemented in Rust. Direct crate deps are TLS/HPACK only (`rustls`, `rustls-pemfile`, `webpki-roots`, `hpack`) — HTTP/1.1 and gRPC health framing are in-tree.

## HOW TO
### Local Run (HTTP)
```shell
./lprobe -port=8080 -endpoint=/
```

### Local Run (gRPC)
```shell
./lprobe -mode=grpc -port=50051
```

### TLS
```shell
./lprobe -mode=http -port=8443 -endpoint=/healthz -tls -tls-ca-cert=/certs/ca.pem
./lprobe -mode=grpc -port=443 -tls -tls-no-verify
./lprobe -mode=grpc -port=443 -tls -tls-client-cert=client.pem -tls-client-key=client.key -tls-server-name=localhost
```

### Add to a Container Image (binary release)
```
ARG LPROBE_VERSION=v0.4.0
ARG TARGETPLATFORM
RUN case ${TARGETPLATFORM} in \
         "linux/amd64")  LPROBE_ARCH=amd64  ;; \
         "linux/arm64")  LPROBE_ARCH=arm64  ;; \
    esac \
 && wget -qO/bin/lprobe https://github.com/fivexl/lprobe/releases/download/${LPROBE_VERSION}/lprobe-linux-${LPROBE_ARCH} \
 && chmod +x /bin/lprobe \
 && rm -f /usr/bin/wget
```

### Add to a Container Image from the LProbe Container
```
FROM scratch
COPY --from=ghcr.io/fivexl/lprobe:latest /lprobe /bin/lprobe
```

### Docker Healthcheck
```
HEALTHCHECK --interval=15s --timeout=5s --start-period=5s --retries=3 CMD [ "lprobe", "-mode=http", "-port=8080", "-endpoint=/healthz" ]
```

See `examples/Dockerfile` for a full nginx sample.

### ECS Healthcheck
```
[ "CMD", "lprobe", "-port=8080", "-endpoint=/healthz"]
```

### Kubernetes (K8s) Healthcheck
```
spec:
  containers:
  - name: server
    image: "[YOUR-DOCKER-IMAGE]"
    ports:
    - containerPort: 8080
    readinessProbe:
      exec:
        command: ["/bin/lprobe", "-port=8080", "-endpoint=/readiness"]
      initialDelaySeconds: 5
    livenessProbe:
      exec:
        command: ["/bin/lprobe", "-port=8080", "-endpoint=/liveness"]
      initialDelaySeconds: 10
```

### Flags
| Flag | Default | Notes |
|------|---------|-------|
| `-mode` | `http` | `http` or `grpc` |
| `-port` | `8080` | loopback port |
| `-endpoint` | `/` | HTTP path |
| `-http-codes` | `200-299` | codes / ranges |
| `-service` | `""` | gRPC health service name |
| `-user-agent` | `lprobe` | request UA |
| `-connect-timeout` | `1s` | dial timeout |
| `-rpc-timeout` | `1s` | gRPC RPC timeout |
| `-rpc-header` | | gRPC metadata `name: value` (repeatable) |
| `-tls` | `false` | enable TLS |
| `-tls-no-verify` | `false` | skip cert verify (INSECURE) |
| `-tls-ca-cert` | | custom CA bundle |
| `-tls-client-cert` / `-tls-client-key` | | mTLS |
| `-tls-server-name` | | SNI / verify name |
| `-ipv6` | `false` | use `::1` |
| `-v` | `false` | verbose |

Not ported from the Go release: `-alts`, `-spiffe`, `-gzip` (rejected with a clear error).

# Dev Guide
```
cargo test
cargo build --release
./target/release/lprobe -mode=http -port=8080 -endpoint=/
./scripts/test.sh
docker build -f Dockerfile.source -t lprobe:local .
```

### Verify a Release
Releases are signed keylessly by this repository's CI and carry SPDX SBOMs and build provenance.

Binaries: check the checksum file's signature, then the binary against it.
```shell
cosign verify-blob checksums.txt \
  --bundle checksums.txt.sigstore.json \
  --certificate-identity-regexp '^https://github\.com/fivexl/lprobe/\.github/workflows/ci\.yml@refs/tags/v' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
sha256sum --ignore-missing -c checksums.txt
gh attestation verify lprobe-linux-amd64 -R fivexl/lprobe
```

Container image:
```shell
cosign verify ghcr.io/fivexl/lprobe:0.4.0 \
  --certificate-identity-regexp '^https://github\.com/fivexl/lprobe/\.github/workflows/ci\.yml@refs/tags/v' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
gh attestation verify oci://ghcr.io/fivexl/lprobe:0.4.0 -R fivexl/lprobe
```

Published artifacts on each `v*` tag:
- Binaries: `lprobe-linux-{amd64,arm64}`, `lprobe-darwin-{amd64,arm64}`, `lprobe-windows-{amd64,arm64}.exe`
- Image: `ghcr.io/fivexl/lprobe:<ver>` (+ `latest`, `*-amd64`, `*-arm64v8`)

## Weekly Review Link

- [Review](https://github.com/fivexl/lprobe/compare/main@%7B7day%7D...main)
- [Review branch-based review](https://github.com/fivexl/lprobe/compare/review...main)
