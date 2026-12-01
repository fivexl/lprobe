//! lprobe — local HTTP health check probe (zero dependencies).
//!
//! Scope mirrors `examples/`: HTTP GET to loopback with `-mode`, `-port`, `-endpoint`.

use std::collections::HashSet;
use std::env;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::process;
use std::time::Duration;

const LOCAL_V4: &str = "127.0.0.1";
const LOCAL_V6: &str = "::1";
const STATUS_INVALID_ARGUMENTS: i32 = 1;

#[derive(Debug)]
struct Config {
    mode: String,
    ipv6: bool,
    port: u16,
    user_agent: String,
    endpoint: String,
    http_codes: String,
    connect_timeout: Duration,
    verbose: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mode: "http".to_string(),
            ipv6: false,
            port: 8080,
            user_agent: "lprobe".to_string(),
            endpoint: "/".to_string(),
            http_codes: "200-299".to_string(),
            connect_timeout: Duration::from_secs(1),
            verbose: false,
        }
    }
}

fn main() {
    let cfg = match parse_args(env::args().skip(1)) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            process::exit(STATUS_INVALID_ARGUMENTS);
        }
    };

    if cfg.mode != "http" {
        eprintln!(
            "Error: Unsupported -mode. Please use one of [\"http\"]"
        );
        process::exit(STATUS_INVALID_ARGUMENTS);
    }

    if let Err(e) = http_health_check(&cfg) {
        // Match Go main(): always exit 1 on HTTP probe failure.
        eprint!("Error: {e}");
        process::exit(1);
    }
}

fn parse_args<I, S>(args: I) -> Result<Config, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut cfg = Config::default();

    for raw in args {
        let arg = raw.as_ref();
        if arg == "-h" || arg == "--help" {
            print_usage();
            process::exit(0);
        }
        if arg == "-v" || arg == "-v=true" {
            cfg.verbose = true;
            continue;
        }
        if arg == "-v=false" {
            cfg.verbose = false;
            continue;
        }
        if arg == "-ipv6" || arg == "-ipv6=true" {
            cfg.ipv6 = true;
            continue;
        }
        if arg == "-ipv6=false" {
            cfg.ipv6 = false;
            continue;
        }

        let (key, value) = split_flag(arg)?;
        match key {
            "mode" => cfg.mode = value.to_string(),
            "port" => {
                cfg.port = value
                    .parse()
                    .map_err(|_| format!("invalid -port: {value}"))?;
            }
            "user-agent" => cfg.user_agent = value.to_string(),
            "endpoint" => cfg.endpoint = value.to_string(),
            "http-codes" => cfg.http_codes = value.to_string(),
            "connect-timeout" => {
                cfg.connect_timeout = parse_duration(value)?;
            }
            "ipv6" => {
                cfg.ipv6 = parse_bool(value)?;
            }
            "v" => {
                cfg.verbose = parse_bool(value)?;
            }
            other => {
                return Err(format!("unknown flag -{other}"));
            }
        }
    }

    if cfg.connect_timeout.is_zero() {
        return Err(format!(
            "-connect-timeout must be greater than zero (specified: {:?})",
            cfg.connect_timeout
        ));
    }

    if cfg.verbose {
        eprintln!("parsed options:");
        eprintln!("> mode={}", cfg.mode);
        eprintln!("> ipv6={}", cfg.ipv6);
        eprintln!("> port={}", cfg.port);
        eprintln!("> endpoint={}", cfg.endpoint);
        eprintln!("> http-codes={}", cfg.http_codes);
        eprintln!("> user-agent={}", cfg.user_agent);
        eprintln!("> connect_timeout={:?}", cfg.connect_timeout);
    }

    Ok(cfg)
}

fn split_flag(arg: &str) -> Result<(&str, &str), String> {
    let body = arg
        .strip_prefix("--")
        .or_else(|| arg.strip_prefix('-'))
        .ok_or_else(|| format!("invalid argument: {arg}"))?;

    if let Some((k, v)) = body.split_once('=') {
        Ok((k, v))
    } else {
        Err(format!(
            "flag -{body} requires a value (use -{body}=VALUE)"
        ))
    }
}

fn parse_bool(v: &str) -> Result<bool, String> {
    match v {
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" => Ok(false),
        _ => Err(format!("invalid bool: {v}")),
    }
}

/// Go `flag.Duration` subset: `1s`, `500ms`, `1m`, plain seconds number.
fn parse_duration(v: &str) -> Result<Duration, String> {
    if let Ok(secs) = v.parse::<u64>() {
        return Ok(Duration::from_secs(secs));
    }
    if let Some(num) = v.strip_suffix("ms") {
        let n: u64 = num
            .parse()
            .map_err(|_| format!("invalid -connect-timeout: {v}"))?;
        return Ok(Duration::from_millis(n));
    }
    if let Some(num) = v.strip_suffix('s') {
        // allow fractional? Go accepts 1.5s — keep integer for simplicity
        if let Ok(n) = num.parse::<u64>() {
            return Ok(Duration::from_secs(n));
        }
        if let Ok(f) = num.parse::<f64>() {
            return Ok(Duration::from_secs_f64(f));
        }
    }
    if let Some(num) = v.strip_suffix('m') {
        let n: u64 = num
            .parse()
            .map_err(|_| format!("invalid -connect-timeout: {v}"))?;
        return Ok(Duration::from_secs(n.saturating_mul(60)));
    }
    Err(format!("invalid -connect-timeout: {v}"))
}

fn parse_http_codes(spec: &str) -> Result<HashSet<u16>, String> {
    let mut set = HashSet::new();
    for part in spec.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some((a, b)) = part.split_once('-') {
            let start: u16 = a
                .trim()
                .parse()
                .map_err(|_| format!("invalid http-codes range: {part}"))?;
            let end: u16 = b
                .trim()
                .parse()
                .map_err(|_| format!("invalid http-codes range: {part}"))?;
            for code in start..=end {
                set.insert(code);
            }
        } else {
            let code: u16 = part
                .parse()
                .map_err(|_| format!("invalid http-codes value: {part}"))?;
            set.insert(code);
        }
    }
    if set.is_empty() {
        return Err("http-codes produced empty set".to_string());
    }
    Ok(set)
}

fn normalize_endpoint(endpoint: &str) -> String {
    if endpoint.starts_with('/') {
        endpoint.to_string()
    } else {
        format!("/{endpoint}")
    }
}

fn http_health_check(cfg: &Config) -> Result<(), String> {
    let endpoint = normalize_endpoint(&cfg.endpoint);
    let valid = parse_http_codes(&cfg.http_codes)?;

    if cfg.verbose {
        let mut codes: Vec<_> = valid.iter().copied().collect();
        codes.sort_unstable();
        eprintln!("Valid HTTP Codes: {codes:?}");
    }

    let host = if cfg.ipv6 { LOCAL_V6 } else { LOCAL_V4 };
    let addr = resolve_addr(host, cfg.port)?;

    if cfg.verbose {
        eprintln!("connecting to {addr} timeout={:?}", cfg.connect_timeout);
    }

    let mut stream = TcpStream::connect_timeout(&addr, cfg.connect_timeout)
        .map_err(|e| format!("failed to execute http request. error={e}"))?;
    stream
        .set_read_timeout(Some(cfg.connect_timeout))
        .map_err(|e| format!("failed to set read timeout. error={e}"))?;
    stream
        .set_write_timeout(Some(cfg.connect_timeout))
        .map_err(|e| format!("failed to set write timeout. error={e}"))?;

    // Host header: bracket IPv6 like Go net/http
    let host_header = if cfg.ipv6 {
        format!("[{LOCAL_V6}]:{}", cfg.port)
    } else {
        format!("{LOCAL_V4}:{}", cfg.port)
    };

    let request = format!(
        "GET {endpoint} HTTP/1.1\r\n\
         Host: {host_header}\r\n\
         User-Agent: {}\r\n\
         Accept: */*\r\n\
         Connection: close\r\n\
         \r\n",
        cfg.user_agent
    );

    stream
        .write_all(request.as_bytes())
        .map_err(|e| format!("failed to execute http request. error={e}"))?;

    let mut buf = Vec::with_capacity(1024);
    let mut tmp = [0u8; 512];
    loop {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                // Status line + headers enough once we see header end, but
                // reading until EOF is fine with Connection: close.
                if buf.windows(4).any(|w| w == b"\r\n\r\n") && buf.len() > 16 {
                    // Keep reading briefly; Connection: close will finish.
                    // For health checks we only need the status line.
                    if let Ok(status) = status_from_buf(&buf) {
                        return check_status(status, &valid);
                    }
                }
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                break;
            }
            Err(e) => {
                return Err(format!("failed to execute http request. error={e}"));
            }
        }
        if buf.len() > 64 * 1024 {
            break;
        }
    }

    let status = status_from_buf(&buf)?;
    check_status(status, &valid)
}

fn resolve_addr(host: &str, port: u16) -> Result<SocketAddr, String> {
    let needle = format!("{host}:{port}");
    needle
        .to_socket_addrs()
        .map_err(|e| format!("failed to resolve {needle}: {e}"))?
        .next()
        .ok_or_else(|| format!("failed to resolve {needle}"))
}

fn status_from_buf(buf: &[u8]) -> Result<u16, String> {
    let text = String::from_utf8_lossy(buf);
    let line = text
        .lines()
        .next()
        .ok_or_else(|| "failed to execute http request. error=empty response".to_string())?;
    // HTTP/1.x <code> <reason>
    let mut parts = line.split_whitespace();
    let version = parts
        .next()
        .ok_or_else(|| format!("invalid HTTP status line: {line}"))?;
    if !version.starts_with("HTTP/") {
        return Err(format!("invalid HTTP status line: {line}"));
    }
    let code_str = parts
        .next()
        .ok_or_else(|| format!("invalid HTTP status line: {line}"))?;
    code_str
        .parse()
        .map_err(|_| format!("invalid HTTP status code: {code_str}"))
}

fn check_status(status: u16, valid: &HashSet<u16>) -> Result<(), String> {
    if valid.contains(&status) {
        Ok(())
    } else {
        eprintln!("HTTP request returned status {status}");
        Err(format!("unexpected HTTP status code: {status}"))
    }
}

fn print_usage() {
    eprintln!(
        "\
lprobe — local HTTP health check probe

Usage:
  lprobe -mode=http -port=80 -endpoint=/

Flags:
  -mode=http              probe mode (only http; default: http)
  -port=8080              loopback port (default: 8080)
  -endpoint=/             HTTP path (default: /)
  -http-codes=200-299     accepted status codes / ranges
  -user-agent=lprobe      User-Agent header
  -connect-timeout=1s     dial/read timeout (Go duration style)
  -ipv6                   use ::1 instead of 127.0.0.1
  -v                      verbose logs
"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn http_codes_range() {
        let s = parse_http_codes("200-299").unwrap();
        assert!(s.contains(&200));
        assert!(s.contains(&299));
        assert!(!s.contains(&300));
    }

    #[test]
    fn http_codes_mixed() {
        let s = parse_http_codes("200,201,202-204").unwrap();
        assert!(s.contains(&200));
        assert!(s.contains(&203));
        assert!(!s.contains(&205));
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
        assert_eq!(parse_duration("2").unwrap(), Duration::from_secs(2));
    }

    #[test]
    fn parse_example_flags() {
        let cfg = parse_args(["-mode=http", "-port=80", "-endpoint=/"]).unwrap();
        assert_eq!(cfg.mode, "http");
        assert_eq!(cfg.port, 80);
        assert_eq!(cfg.endpoint, "/");
    }
}
