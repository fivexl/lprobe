//! Spawns a tiny plaintext gRPC Health server and probes it with the lprobe binary.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

fn frame(ty: u8, flags: u8, sid: u32, payload: &[u8]) -> Vec<u8> {
    let len = payload.len();
    let mut out = vec![
        ((len >> 16) & 0xff) as u8,
        ((len >> 8) & 0xff) as u8,
        (len & 0xff) as u8,
        ty,
        flags,
        ((sid >> 24) & 0xff) as u8,
        ((sid >> 16) & 0xff) as u8,
        ((sid >> 8) & 0xff) as u8,
        (sid & 0xff) as u8,
    ];
    out.extend_from_slice(payload);
    out
}

fn read_frame(sock: &mut TcpStream, buf: &mut Vec<u8>) -> std::io::Result<(u8, u8, u32, Vec<u8>)> {
    while buf.len() < 9 {
        let mut tmp = [0u8; 2048];
        let n = sock.read(&mut tmp)?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "eof header",
            ));
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let len = ((buf[0] as usize) << 16) | ((buf[1] as usize) << 8) | (buf[2] as usize);
    let ty = buf[3];
    let flags = buf[4];
    let id = u32::from_be_bytes([buf[5], buf[6], buf[7], buf[8]]) & 0x7fff_ffff;
    buf.drain(..9);
    while buf.len() < len {
        let mut tmp = [0u8; 2048];
        let n = sock.read(&mut tmp)?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "eof payload",
            ));
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let payload = buf.drain(..len).collect();
    Ok((ty, flags, id, payload))
}

fn lit(k: &str, v: &str) -> Vec<u8> {
    let mut out = vec![0x00, k.len() as u8];
    out.extend_from_slice(k.as_bytes());
    out.push(v.len() as u8);
    out.extend_from_slice(v.as_bytes());
    out
}

fn serve_once(mut sock: TcpStream) -> std::io::Result<()> {
    sock.set_nodelay(true)?;
    sock.set_read_timeout(Some(Duration::from_secs(3)))?;
    sock.set_write_timeout(Some(Duration::from_secs(3)))?;

    let mut preface = [0u8; 24];
    sock.read_exact(&mut preface)?;
    if &preface != b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n" {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "bad preface",
        ));
    }

    let mut buf = Vec::new();
    let _ = read_frame(&mut sock, &mut buf)?; // client SETTINGS
    sock.write_all(&frame(0x4, 0, 0, &[]))?; // server SETTINGS
    sock.write_all(&frame(0x4, 0x1, 0, &[]))?; // ACK client SETTINGS

    let mut stream_id = 1u32;
    loop {
        let (ty, flags, id, _payload) = read_frame(&mut sock, &mut buf)?;
        if ty == 0x4 && flags & 0x1 == 0 {
            sock.write_all(&frame(0x4, 0x1, 0, &[]))?;
            continue;
        }
        if ty == 0x1 {
            stream_id = id;
            continue;
        }
        if ty == 0x0 {
            stream_id = id;
            if flags & 0x1 != 0 {
                break;
            }
        }
    }

    let mut hdrs = lit(":status", "200");
    hdrs.extend(lit("content-type", "application/grpc"));
    sock.write_all(&frame(0x1, 0x4, stream_id, &hdrs))?;

    let data = [0, 0, 0, 0, 2, 0x08, 0x01];
    sock.write_all(&frame(0x0, 0x0, stream_id, &data))?;

    let trailers = lit("grpc-status", "0");
    sock.write_all(&frame(0x1, 0x5, stream_id, &trailers))?;
    Ok(())
}

#[test]
fn grpc_plaintext_health_serving() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = mpsc::channel::<String>();

    thread::spawn(move || {
        match listener.accept() {
            Ok((sock, _)) => {
                if let Err(e) = serve_once(sock) {
                    let _ = tx.send(format!("server error: {e}"));
                } else {
                    let _ = tx.send("ok".into());
                }
            }
            Err(e) => {
                let _ = tx.send(format!("accept error: {e}"));
            }
        }
    });

    thread::sleep(Duration::from_millis(20));

    let bin = env!("CARGO_BIN_EXE_lprobe");
    let out = Command::new(bin)
        .args(["-mode=grpc", &format!("-port={port}"), "-v"])
        .output()
        .expect("run lprobe");

    let server_msg = rx.recv_timeout(Duration::from_secs(3)).unwrap_or_else(|e| e.to_string());

    assert!(
        out.status.success(),
        "probe failed: stdout={} stderr={} server={server_msg}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(server_msg, "ok", "server side failed");
}
