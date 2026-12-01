use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

pub const LOCAL_V4: &str = "127.0.0.1";
pub const LOCAL_V6: &str = "::1";

pub fn resolve_addr(host: &str, port: u16) -> Result<SocketAddr, String> {
    let needle = format!("{host}:{port}");
    needle
        .to_socket_addrs()
        .map_err(|e| format!("failed to resolve {needle}: {e}"))?
        .next()
        .ok_or_else(|| format!("failed to resolve {needle}"))
}

pub fn dial(host: &str, port: u16, timeout: Duration) -> Result<TcpStream, String> {
    let addr = resolve_addr(host, port)?;
    let stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| format!("failed to connect: {e}"))?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|e| format!("failed to set read timeout. error={e}"))?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|e| format!("failed to set write timeout. error={e}"))?;
    Ok(stream)
}

pub fn host_header(ipv6: bool, port: u16) -> String {
    if ipv6 {
        format!("[{LOCAL_V6}]:{port}")
    } else {
        format!("{LOCAL_V4}:{port}")
    }
}

pub fn loopback_host(ipv6: bool) -> &'static str {
    if ipv6 {
        LOCAL_V6
    } else {
        LOCAL_V4
    }
}
