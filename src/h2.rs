//! Minimal HTTP/2 client framing for a single unary gRPC call.

use std::io::{Read, Write};

const PREFACE: &[u8] = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n";
const FRAME_DATA: u8 = 0x0;
const FRAME_HEADERS: u8 = 0x1;
const FRAME_RST_STREAM: u8 = 0x3;
const FRAME_SETTINGS: u8 = 0x4;
const FRAME_PING: u8 = 0x6;
const FRAME_GOAWAY: u8 = 0x7;
const FRAME_WINDOW_UPDATE: u8 = 0x8;

const FLAG_END_STREAM: u8 = 0x1;
const FLAG_END_HEADERS: u8 = 0x4;
const FLAG_ACK: u8 = 0x1;

pub struct H2Conn<'a, S> {
    sock: &'a mut S,
    buf: Vec<u8>,
    peer_window: i32,
    stream_window: i32,
    decoder: hpack::Decoder<'static>,
}

impl<'a, S: Read + Write> H2Conn<'a, S> {
    pub fn handshake(sock: &'a mut S) -> Result<Self, String> {
        sock.write_all(PREFACE)
            .map_err(|e| format!("h2 preface write failed: {e}"))?;
        // Empty SETTINGS
        write_frame(sock, FRAME_SETTINGS, 0, 0, &[])?;
        let mut conn = Self {
            sock,
            buf: Vec::new(),
            peer_window: 65535,
            stream_window: 65535,
            decoder: hpack::Decoder::new(),
        };
        // Read until SETTINGS, then ACK.
        loop {
            let (ty, flags, _id, payload) = conn.read_frame()?;
            match ty {
                FRAME_SETTINGS => {
                    if flags & FLAG_ACK == 0 {
                        // apply window size if present (id 0x4)
                        let mut i = 0;
                        while i + 6 <= payload.len() {
                            let id = u16::from_be_bytes([payload[i], payload[i + 1]]);
                            let val = u32::from_be_bytes([
                                payload[i + 2],
                                payload[i + 3],
                                payload[i + 4],
                                payload[i + 5],
                            ]);
                            if id == 0x4 {
                                conn.peer_window = val as i32;
                            }
                            i += 6;
                        }
                        write_frame(&mut conn.sock, FRAME_SETTINGS, FLAG_ACK, 0, &[])?;
                        break;
                    }
                }
                FRAME_WINDOW_UPDATE => {
                    if payload.len() == 4 {
                        let inc = u32::from_be_bytes([
                            payload[0], payload[1], payload[2], payload[3],
                        ]) as i32;
                        conn.peer_window = conn.peer_window.saturating_add(inc);
                    }
                }
                FRAME_GOAWAY => {
                    return Err("h2 goaway during handshake".into());
                }
                _ => {}
            }
        }
        Ok(conn)
    }

    pub fn unary_grpc(
        &mut self,
        path: &str,
        scheme: &str,
        authority: &str,
        user_agent: &str,
        extra_headers: &[(String, String)],
        message: &[u8],
    ) -> Result<(u32, Vec<u8>, Vec<(String, String)>), String> {
        let mut hdrs = Vec::new();
        encode_pseudo(&mut hdrs, ":method", "POST");
        encode_pseudo(&mut hdrs, ":scheme", scheme);
        encode_pseudo(&mut hdrs, ":path", path);
        encode_pseudo(&mut hdrs, ":authority", authority);
        encode_literal(&mut hdrs, "content-type", "application/grpc");
        encode_literal(&mut hdrs, "user-agent", user_agent);
        encode_literal(&mut hdrs, "te", "trailers");
        for (k, v) in extra_headers {
            encode_literal(&mut hdrs, k, v);
        }

        write_frame(
            &mut self.sock,
            FRAME_HEADERS,
            FLAG_END_HEADERS,
            1,
            &hdrs,
        )?;

        // gRPC length-prefixed message
        let mut data = Vec::with_capacity(5 + message.len());
        data.push(0); // no compression
        data.extend_from_slice(&(message.len() as u32).to_be_bytes());
        data.extend_from_slice(message);

        if data.len() as i32 > self.stream_window || data.len() as i32 > self.peer_window {
            // send window update to ourselves isn't needed; request is small
        }
        write_frame(
            &mut self.sock,
            FRAME_DATA,
            FLAG_END_STREAM,
            1,
            &data,
        )?;

        let mut grpc_msgs = Vec::new();
        let mut trailers = Vec::new();
        let mut http_status: u32 = 0;
        let mut saw_end = false;

        while !saw_end {
            let (ty, flags, id, payload) = self.read_frame()?;
            match ty {
                FRAME_SETTINGS if flags & FLAG_ACK == 0 => {
                    write_frame(&mut self.sock, FRAME_SETTINGS, FLAG_ACK, 0, &[])?;
                }
                FRAME_PING if flags & FLAG_ACK == 0 => {
                    write_frame(&mut self.sock, FRAME_PING, FLAG_ACK, 0, &payload)?;
                }
                FRAME_WINDOW_UPDATE => {
                    if payload.len() == 4 {
                        let inc = u32::from_be_bytes([
                            payload[0], payload[1], payload[2], payload[3],
                        ]) as i32;
                        if id == 0 {
                            self.peer_window = self.peer_window.saturating_add(inc);
                        } else {
                            self.stream_window = self.stream_window.saturating_add(inc);
                        }
                    }
                }
                FRAME_HEADERS if id == 1 => {
                    // Skip optional Pad/Priority preface before HPACK block.
                    let mut p = &payload[..];
                    if flags & 0x8 != 0 {
                        // PADDED
                        if p.is_empty() {
                            return Err("padded headers missing pad length".into());
                        }
                        let pad = p[0] as usize;
                        p = &p[1..];
                        if p.len() < pad {
                            return Err("padded headers truncated".into());
                        }
                        p = &p[..p.len() - pad];
                    }
                    if flags & 0x20 != 0 {
                        // PRIORITY
                        if p.len() < 5 {
                            return Err("priority headers truncated".into());
                        }
                        p = &p[5..];
                    }
                    let decoded = decode_header_block(&mut self.decoder, p)?;
                    for (k, v) in decoded {
                        if k == ":status" {
                            http_status = v.parse().unwrap_or(0);
                        } else if k.starts_with(':') {
                            continue;
                        } else {
                            trailers.push((k, v));
                        }
                    }
                    if flags & FLAG_END_STREAM != 0 {
                        saw_end = true;
                    }
                }
                FRAME_DATA if id == 1 => {
                    grpc_msgs.extend_from_slice(&payload);
                    // replenish window
                    if !payload.is_empty() {
                        let mut wu = (payload.len() as u32).to_be_bytes().to_vec();
                        // length already 4 bytes
                        write_frame(&mut self.sock, FRAME_WINDOW_UPDATE, 0, 0, &wu)?;
                        write_frame(&mut self.sock, FRAME_WINDOW_UPDATE, 0, 1, &wu)?;
                        let _ = &mut wu;
                    }
                    if flags & FLAG_END_STREAM != 0 {
                        saw_end = true;
                    }
                }
                FRAME_RST_STREAM if id == 1 => {
                    return Err(format!("h2 rst_stream: {:02x?}", payload));
                }
                FRAME_GOAWAY => {
                    return Err("h2 goaway".into());
                }
                _ => {}
            }
        }

        Ok((http_status, grpc_msgs, trailers))
    }

    fn read_frame(&mut self) -> Result<(u8, u8, u32, Vec<u8>), String> {
        while self.buf.len() < 9 {
            self.fill()?;
        }
        let len =
            ((self.buf[0] as usize) << 16) | ((self.buf[1] as usize) << 8) | (self.buf[2] as usize);
        let ty = self.buf[3];
        let flags = self.buf[4];
        let id = u32::from_be_bytes([self.buf[5], self.buf[6], self.buf[7], self.buf[8]])
            & 0x7fff_ffff;
        self.buf.drain(..9);
        while self.buf.len() < len {
            self.fill()?;
        }
        let payload = self.buf.drain(..len).collect();
        Ok((ty, flags, id, payload))
    }

    fn fill(&mut self) -> Result<(), String> {
        let mut tmp = [0u8; 4096];
        let n = self
            .sock
            .read(&mut tmp)
            .map_err(|e| format!("h2 read failed: {e}"))?;
        if n == 0 {
            return Err("h2 connection closed".into());
        }
        self.buf.extend_from_slice(&tmp[..n]);
        Ok(())
    }
}

fn write_frame(
    sock: &mut impl Write,
    ty: u8,
    flags: u8,
    stream_id: u32,
    payload: &[u8],
) -> Result<(), String> {
    let len = payload.len();
    if len > 0xffff {
        return Err("h2 frame too large".into());
    }
    let mut hdr = [
        ((len >> 16) & 0xff) as u8,
        ((len >> 8) & 0xff) as u8,
        (len & 0xff) as u8,
        ty,
        flags,
        ((stream_id >> 24) & 0xff) as u8,
        ((stream_id >> 16) & 0xff) as u8,
        ((stream_id >> 8) & 0xff) as u8,
        (stream_id & 0xff) as u8,
    ];
    // clear reserved bit
    hdr[5] &= 0x7f;
    sock.write_all(&hdr)
        .map_err(|e| format!("h2 frame hdr write failed: {e}"))?;
    if !payload.is_empty() {
        sock.write_all(payload)
            .map_err(|e| format!("h2 frame payload write failed: {e}"))?;
    }
    Ok(())
}

fn encode_pseudo(out: &mut Vec<u8>, name: &str, value: &str) {
    // Literal without indexing — new name
    out.push(0x00);
    encode_string(out, name);
    encode_string(out, value);
}

fn encode_literal(out: &mut Vec<u8>, name: &str, value: &str) {
    out.push(0x00);
    encode_string(out, name);
    encode_string(out, value);
}

fn encode_string(out: &mut Vec<u8>, s: &str) {
    let b = s.as_bytes();
    // H=0, 7-bit length (assume < 127)
    if b.len() > 127 {
        // rare for our headers
        out.push(0x7f);
        let mut n = b.len() - 127;
        loop {
            let mut byte = (n & 0x7f) as u8;
            n >>= 7;
            if n != 0 {
                byte |= 0x80;
            }
            out.push(byte);
            if n == 0 {
                break;
            }
        }
    } else {
        out.push(b.len() as u8);
    }
    out.extend_from_slice(b);
}

fn decode_header_block(
    decoder: &mut hpack::Decoder<'static>,
    block: &[u8],
) -> Result<Vec<(String, String)>, String> {
    let headers = decoder
        .decode(block)
        .map_err(|e| format!("hpack decode failed: {e:?}"))?;
    Ok(headers
        .into_iter()
        .map(|(k, v)| {
            (
                String::from_utf8_lossy(&k).into_owned(),
                String::from_utf8_lossy(&v).into_owned(),
            )
        })
        .collect())
}
