use std::io::{Read, Write};
use std::sync::Arc;
use std::time::Instant;

use rustls::ClientConnection;
use rustls::StreamOwned;

use crate::config::Config;
use crate::h2::H2Conn;
use crate::netutil::{dial, host_header, loopback_host};
use crate::tls_util::{self, TlsOptions};

const SERVING: i32 = 1;

pub fn grpc_health_check(cfg: &Config) -> Result<(), String> {
    let host = loopback_host(cfg.ipv6);
    let authority = host_header(cfg.ipv6, cfg.port);

    if cfg.verbose {
        eprintln!(
            "establishing connection to {host}:{} tls={}",
            cfg.port, cfg.tls
        );
    }
    let conn_start = Instant::now();

    let tcp = dial(host, cfg.port, cfg.connect_timeout).map_err(|e| {
        eprintln!(
            "error: failed to connect service at \"{host}:{}\": {e}",
            cfg.port
        );
        e
    })?;

    let msg = encode_health_request(&cfg.service);
    let path = "/grpc.health.v1.Health/Check";

    if cfg.tls {
        let tls_cfg = tls_util::build_client_config(&TlsOptions {
            no_verify: cfg.tls_no_verify,
            ca_cert: &cfg.tls_ca_cert,
            client_cert: &cfg.tls_client_cert,
            client_key: &cfg.tls_client_key,
            server_name: &cfg.tls_server_name,
            alpn_h2: true,
        })?;
        let server_name = tls_util::server_name_for(&cfg.tls_server_name, cfg.ipv6)?;
        let conn = ClientConnection::new(Arc::clone(&tls_cfg), server_name)
            .map_err(|e| format!("failed to initialize tls credentials. error={e}"))?;
        let mut tls = StreamOwned::new(conn, tcp);
        if cfg.verbose {
            eprintln!("connection established (took {:?})", conn_start.elapsed());
        }
        let rpc_start = Instant::now();
        run_check(&mut tls, path, "https", &authority, cfg, &msg)?;
        if cfg.verbose {
            eprintln!(
                "time elapsed: connect={:?} rpc={:?}",
                conn_start.elapsed(),
                rpc_start.elapsed()
            );
        }
    } else {
        let mut sock = tcp;
        if cfg.verbose {
            eprintln!("connection established (took {:?})", conn_start.elapsed());
        }
        let rpc_start = Instant::now();
        run_check(&mut sock, path, "http", &authority, cfg, &msg)?;
        if cfg.verbose {
            eprintln!(
                "time elapsed: connect={:?} rpc={:?}",
                conn_start.elapsed(),
                rpc_start.elapsed()
            );
        }
    }

    Ok(())
}

fn run_check<S: Read + Write>(
    sock: &mut S,
    path: &str,
    scheme: &str,
    authority: &str,
    cfg: &Config,
    msg: &[u8],
) -> Result<(), String> {
    let mut h2 = H2Conn::handshake(sock)?;
    let (http_status, grpc_bytes, trailers) =
        h2.unary_grpc(path, scheme, authority, &cfg.user_agent, &cfg.rpc_headers, msg)?;

    if http_status != 0 && http_status != 200 {
        eprintln!("error: health rpc failed: http status {http_status}");
        return Err("ERR".into());
    }

    let grpc_status = trailers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("grpc-status"))
        .map(|(_, v)| v.as_str())
        .unwrap_or("0");
    if grpc_status != "0" {
        let gmsg = trailers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("grpc-message"))
            .map(|(_, v)| v.as_str())
            .unwrap_or("");
        if grpc_status == "12" {
            eprintln!(
                "error: this server does not implement the grpc health protocol (grpc.health.v1.Health): {gmsg}"
            );
        } else if grpc_status == "4" {
            eprintln!(
                "timeout: health rpc did not complete within {:?}",
                cfg.rpc_timeout
            );
        } else {
            eprintln!("error: health rpc failed: grpc-status={grpc_status} {gmsg}");
        }
        return Err("ERR".into());
    }

    let status = decode_health_status(&grpc_bytes)?;
    if status != SERVING {
        let name = match status {
            0 => "UNKNOWN",
            1 => "SERVING",
            2 => "NOT_SERVING",
            3 => "SERVICE_UNKNOWN",
            _ => "UNKNOWN",
        };
        return Err(name.into());
    }
    Ok(())
}

fn encode_health_request(service: &str) -> Vec<u8> {
    if service.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    out.push(0x0a);
    encode_varint(service.len() as u64, &mut out);
    out.extend_from_slice(service.as_bytes());
    out
}

fn encode_varint(mut v: u64, out: &mut Vec<u8>) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn decode_health_status(grpc_payload: &[u8]) -> Result<i32, String> {
    if grpc_payload.len() < 5 {
        return Ok(0);
    }
    let compressed = grpc_payload[0];
    if compressed != 0 {
        return Err("grpc compressed responses are not supported".into());
    }
    let len = u32::from_be_bytes([
        grpc_payload[1],
        grpc_payload[2],
        grpc_payload[3],
        grpc_payload[4],
    ]) as usize;
    if grpc_payload.len() < 5 + len {
        return Err("truncated grpc message".into());
    }
    let msg = &grpc_payload[5..5 + len];
    let mut i = 0;
    while i < msg.len() {
        let key = msg[i];
        i += 1;
        let field = key >> 3;
        let wire = key & 0x7;
        if field == 1 && wire == 0 {
            let (v, _) = decode_varint(msg, i)?;
            return Ok(v as i32);
        }
        match wire {
            0 => {
                let (_, ni) = decode_varint(msg, i)?;
                i = ni;
            }
            1 => i += 8,
            2 => {
                let (l, ni) = decode_varint(msg, i)?;
                i = ni + l as usize;
            }
            5 => i += 4,
            _ => return Err("unsupported protobuf wire type".into()),
        }
    }
    Ok(0)
}

fn decode_varint(buf: &[u8], mut i: usize) -> Result<(u64, usize), String> {
    let mut shift = 0;
    let mut out = 0u64;
    while i < buf.len() {
        let b = buf[i];
        i += 1;
        out |= ((b & 0x7f) as u64) << shift;
        if b & 0x80 == 0 {
            return Ok((out, i));
        }
        shift += 7;
        if shift > 63 {
            return Err("varint overflow".into());
        }
    }
    Err("truncated varint".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_empty_service() {
        assert!(encode_health_request("").is_empty());
    }

    #[test]
    fn encode_named_service() {
        let b = encode_health_request("foo");
        assert_eq!(b[0], 0x0a);
        assert_eq!(&b[2..], b"foo");
    }

    #[test]
    fn decode_serving() {
        let grpc = vec![0, 0, 0, 0, 2, 0x08, 0x01];
        assert_eq!(decode_health_status(&grpc).unwrap(), 1);
    }
}
