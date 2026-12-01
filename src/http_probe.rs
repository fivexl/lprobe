use std::collections::HashSet;
use std::io::{Read, Write};
use std::sync::Arc;

use rustls::ClientConnection;
use rustls::StreamOwned;

use crate::config::Config;
use crate::netutil::{dial, host_header, loopback_host};
use crate::tls_util::{self, TlsOptions};

pub fn http_health_check(cfg: &Config) -> Result<(), String> {
    let endpoint = normalize_endpoint(&cfg.endpoint);
    let valid = parse_http_codes(&cfg.http_codes)?;

    if cfg.verbose {
        let mut codes: Vec<_> = valid.iter().copied().collect();
        codes.sort_unstable();
        eprintln!("Valid HTTP Codes: {codes:?}");
    }

    let host = loopback_host(cfg.ipv6);
    if cfg.verbose {
        eprintln!(
            "connecting to {host}:{} timeout={:?} tls={}",
            cfg.port, cfg.connect_timeout, cfg.tls
        );
    }

    let tcp = dial(host, cfg.port, cfg.connect_timeout)
        .map_err(|e| format!("failed to execute http request. error={e}"))?;

    let host_hdr = host_header(cfg.ipv6, cfg.port);
    let request = format!(
        "GET {endpoint} HTTP/1.1\r\n\
         Host: {host_hdr}\r\n\
         User-Agent: {}\r\n\
         Accept: */*\r\n\
         Connection: close\r\n\
         \r\n",
        cfg.user_agent
    );

    let mut buf = Vec::with_capacity(1024);
    if cfg.tls {
        let tls_cfg = tls_util::build_client_config(&TlsOptions {
            no_verify: cfg.tls_no_verify,
            ca_cert: &cfg.tls_ca_cert,
            client_cert: &cfg.tls_client_cert,
            client_key: &cfg.tls_client_key,
            server_name: &cfg.tls_server_name,
            alpn_h2: false,
        })?;
        let server_name = tls_util::server_name_for(&cfg.tls_server_name, cfg.ipv6)?;
        let conn = ClientConnection::new(Arc::clone(&tls_cfg), server_name)
            .map_err(|e| format!("failed to initialize tls credentials. error={e}"))?;
        let mut tls = StreamOwned::new(conn, tcp);
        tls.write_all(request.as_bytes())
            .map_err(|e| format!("failed to execute http request. error={e}"))?;
        read_http_response(&mut tls, &mut buf)?;
    } else {
        let mut stream = tcp;
        stream
            .write_all(request.as_bytes())
            .map_err(|e| format!("failed to execute http request. error={e}"))?;
        read_http_response(&mut stream, &mut buf)?;
    }

    let status = status_from_buf(&buf)?;
    check_status(status, &valid)
}

fn read_http_response(stream: &mut impl Read, buf: &mut Vec<u8>) -> Result<(), String> {
    let mut tmp = [0u8; 512];
    loop {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") && status_from_buf(buf).is_ok() {
                    // Have status line; Connection: close will finish, but enough for probe.
                    if buf.len() > 16 {
                        return Ok(());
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
    Ok(())
}

pub fn normalize_endpoint(endpoint: &str) -> String {
    if endpoint.starts_with('/') {
        endpoint.to_string()
    } else {
        format!("/{endpoint}")
    }
}

pub fn parse_http_codes(spec: &str) -> Result<HashSet<u16>, String> {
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

fn status_from_buf(buf: &[u8]) -> Result<u16, String> {
    let text = String::from_utf8_lossy(buf);
    let line = text
        .lines()
        .next()
        .ok_or_else(|| "failed to execute http request. error=empty response".to_string())?;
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
