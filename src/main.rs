//! lprobe — local HTTP/gRPC health check probe.
//!
//! TLS via rustls. gRPC health framing is implemented in-tree (no gRPC framework crate).

mod config;
mod grpc_probe;
mod h2;
mod http_probe;
mod netutil;
mod tls_util;

use std::env;
use std::process;

use config::parse_args;

const STATUS_INVALID_ARGUMENTS: i32 = 1;

fn main() {
    let cfg = match parse_args(env::args().skip(1)) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            process::exit(STATUS_INVALID_ARGUMENTS);
        }
    };

    match cfg.mode.as_str() {
        "http" => {
            if let Err(e) = http_probe::http_health_check(&cfg) {
                eprint!("Error: {e}");
                process::exit(1);
            }
        }
        "grpc" => {
            if let Err(e) = grpc_probe::grpc_health_check(&cfg) {
                eprint!("Error: {e}");
                process::exit(1);
            }
        }
        _ => {
            eprintln!(
                "Error: Unsupported -mode. Please use one of {:?}",
                ["http", "grpc"]
            );
            process::exit(STATUS_INVALID_ARGUMENTS);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::parse_duration;
    use crate::http_probe::{normalize_endpoint, parse_http_codes};
    use std::time::Duration;

    #[test]
    fn http_codes_range() {
        let s = parse_http_codes("200-299").unwrap();
        assert!(s.contains(&200));
        assert!(s.contains(&299));
        assert!(!s.contains(&300));
    }

    #[test]
    fn endpoint_slash() {
        assert_eq!(normalize_endpoint("healthz"), "/healthz");
        assert_eq!(normalize_endpoint("/ok"), "/ok");
    }

    #[test]
    fn duration_go_style() {
        assert_eq!(parse_duration("1s").unwrap(), Duration::from_secs(1));
        assert_eq!(parse_duration("500ms").unwrap(), Duration::from_millis(500));
    }

    #[test]
    fn parse_grpc_and_tls_flags() {
        let cfg = parse_args([
            "-mode=grpc",
            "-port=50051",
            "-tls",
            "-tls-no-verify",
            "-service=foo",
            "-rpc-header=x-test: 1",
        ])
        .unwrap();
        assert_eq!(cfg.mode, "grpc");
        assert!(cfg.tls);
        assert!(cfg.tls_no_verify);
        assert_eq!(cfg.service, "foo");
        assert_eq!(cfg.rpc_headers, vec![("x-test".into(), "1".into())]);
    }

    #[test]
    fn tls_requires_flag_for_ca() {
        let err = parse_args(["-tls-ca-cert=/tmp/ca.pem"]).unwrap_err();
        assert!(err.contains("-tls"));
    }

}
