//! Server List Ping — the unauthenticated status query every Minecraft client
//! uses for the server list.
//!
//! It logs nobody in and asks for no session, so it answers the one question
//! that matters before launching at an offline-mode server: is it up, and is it
//! the version we are about to start. Framing is VarInt-length-prefixed packets
//! over plain TCP.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct ServerStatus {
    pub host: String,
    pub version_name: String,
    pub protocol: i64,
    pub players_online: u64,
    pub players_max: u64,
    pub description: String,
    pub latency_ms: u128,
}

impl std::fmt::Display for ServerStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} {} (protocol {}) — {}/{}, {} ms",
            self.host,
            self.version_name,
            self.protocol,
            self.players_online,
            self.players_max,
            self.latency_ms
        )
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    #[error("could not resolve {0}")]
    Resolve(String),
    #[error("could not connect to {host}: {source}")]
    Connect {
        host: String,
        #[source]
        source: std::io::Error,
    },
    #[error("the server did not answer the status query: {0}")]
    Protocol(String),
    #[error("the server sent an unreadable status: {0}")]
    Json(String),
}

fn put_varint(out: &mut Vec<u8>, value: i64) {
    let mut bits = value as u32;
    loop {
        if bits & !0x7F == 0 {
            out.push(bits as u8);
            return;
        }
        out.push((bits as u8 & 0x7F) | 0x80);
        bits >>= 7;
    }
}

fn put_string(out: &mut Vec<u8>, text: &str) {
    put_varint(out, text.len() as i64);
    out.extend_from_slice(text.as_bytes());
}

fn prefixed(body: &[u8]) -> Vec<u8> {
    let mut packet = Vec::new();
    put_varint(&mut packet, body.len() as i64);
    packet.extend_from_slice(body);
    packet
}

fn read_varint<R: Read>(reader: &mut R) -> Result<i64, ServerError> {
    let mut value: u32 = 0;
    for position in 0..5 {
        let mut byte = [0u8; 1];
        reader
            .read_exact(&mut byte)
            .map_err(|e| ServerError::Protocol(e.to_string()))?;
        value |= ((byte[0] & 0x7F) as u32) << (position * 7);
        if byte[0] & 0x80 == 0 {
            return Ok(value as i32 as i64);
        }
    }
    Err(ServerError::Protocol("VarInt longer than 5 bytes".into()))
}

fn read_string<R: Read>(reader: &mut R) -> Result<String, ServerError> {
    let len = read_varint(reader)?;
    let len = usize::try_from(len).map_err(|_| ServerError::Protocol("negative string length".into()))?;
    if len > 400_000 {
        return Err(ServerError::Protocol(format!("status payload too large: {len} bytes")));
    }
    let mut buf = vec![0u8; len];
    reader
        .read_exact(&mut buf)
        .map_err(|e| ServerError::Protocol(e.to_string()))?;
    String::from_utf8(buf).map_err(|e| ServerError::Protocol(e.to_string()))
}

/// Ask `host:port` for its status. `-1` for the protocol version is what tells
/// the server this is a status request rather than a login attempt.
pub fn ping(host: &str, port: u16, timeout: Duration) -> Result<ServerStatus, ServerError> {
    let addr = (host, port)
        .to_socket_addrs()
        .map_err(|_| ServerError::Resolve(format!("{host}:{port}")))?
        .next()
        .ok_or_else(|| ServerError::Resolve(format!("{host}:{port}")))?;

    let started = Instant::now();
    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|e| ServerError::Connect { host: host.to_string(), source: e })?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|e| ServerError::Protocol(e.to_string()))?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|e| ServerError::Protocol(e.to_string()))?;

    let mut handshake = Vec::new();
    put_varint(&mut handshake, 0x00);
    put_varint(&mut handshake, -1);
    put_string(&mut handshake, host);
    handshake.extend_from_slice(&port.to_be_bytes());
    put_varint(&mut handshake, 1);
    stream.write_all(&prefixed(&handshake))
        .map_err(|e| ServerError::Connect { host: host.to_string(), source: e })?;

    stream
        .write_all(&prefixed(&[0x01]))
        .map_err(|e| ServerError::Connect { host: host.to_string(), source: e })?;

    let length = read_varint(&mut stream)?;
    let length = usize::try_from(length)
        .map_err(|_| ServerError::Protocol("negative packet length".into()))?;
    if length > 400_000 {
        return Err(ServerError::Protocol(format!("status packet too large: {length}")));
    }
    let mut payload = vec![0u8; length];
    stream
        .read_exact(&mut payload)
        .map_err(|e| ServerError::Protocol(e.to_string()))?;
    let latency_ms = started.elapsed().as_millis();

    let mut cursor = std::io::Cursor::new(payload);
    let packet_id = read_varint(&mut cursor)?;
    if packet_id != 0x01 {
        return Err(ServerError::Protocol(format!("expected packet 0x01, got {packet_id}")));
    }
    let json = read_string(&mut cursor)?;
    let value: serde_json::Value =
        serde_json::from_str(&json).map_err(|e| ServerError::Json(e.to_string()))?;

    let text = |path: &[&str]| -> String {
        let mut node = &value;
        for key in path {
            match node.get(key) {
                Some(next) => node = next,
                None => return String::new(),
            }
        }
        match node {
            serde_json::Value::String(s) => s.clone(),
            serde_json::Value::Object(map) => map
                .get("text")
                .and_then(|t| t.as_str())
                .unwrap_or_default()
                .to_string(),
            other => other.to_string(),
        }
    };
    let number = |path: &[&str]| -> u64 {
        let mut node = &value;
        for key in path {
            match node.get(key) {
                Some(next) => node = next,
                None => return 0,
            }
        }
        node.as_u64().unwrap_or_default()
    };

    Ok(ServerStatus {
        host: format!("{host}:{port}"),
        version_name: text(&["version", "name"]),
        protocol: value
            .get("version")
            .and_then(|v| v.get("protocol"))
            .and_then(|p| p.as_i64())
            .unwrap_or_default(),
        players_online: number(&["players", "online"]),
        players_max: number(&["players", "max"]),
        description: text(&["description"]),
        latency_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server that answers the status query the way Paper does, so the
    /// framing is tested without a network.
    ///
    /// The client sends its handshake and its status request as separate
    /// writes. Replying after the first one races the second, so drain until
    /// the client goes quiet, then answer.
    fn fake_server(json: &'static str) -> u16 {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let Ok((mut socket, _)) = listener.accept() else { return };
            let _ = socket.set_read_timeout(Some(Duration::from_millis(60)));
            let mut drain = [0u8; 256];
            loop {
                match socket.read(&mut drain) {
                    Ok(0) => break,
                    Ok(_) => continue,
                    Err(_) => break,
                }
            }
            let mut body = vec![0x01];
            put_string(&mut body, json);
            let _ = socket.write_all(&prefixed(&body));
            let _ = socket.flush();
            // Let the reply reach the client before the socket closes.
            std::thread::sleep(Duration::from_millis(30));
        });
        port
    }

    #[test]
    fn reads_a_status_response() {
        let port = fake_server(
            r#"{"version":{"name":"Paper 26.3","protocol":772},
                "players":{"max":100,"online":7},
                "description":{"text":"WaffySMP offline mode"},"enforceSecureProfile":false}"#,
        );
        let status = ping("127.0.0.1", port, Duration::from_secs(10)).unwrap();
        assert_eq!(status.version_name, "Paper 26.3");
        assert_eq!(status.protocol, 772);
        assert_eq!(status.players_online, 7);
        assert_eq!(status.players_max, 100);
        assert_eq!(status.description, "WaffySMP offline mode");
        assert!(status.to_string().contains("7/100"));
    }

    #[test]
    fn reads_a_plain_string_description() {
        let port = fake_server(r#"{"version":{"name":"26.3"},"description":"hello"}"#);
        let status = ping("127.0.0.1", port, Duration::from_secs(10)).unwrap();
        assert_eq!(status.description, "hello");
        assert_eq!(status.players_max, 0);
    }

    #[test]
    fn nothing_listening_is_a_connect_error_not_a_panic() {
        // Port 1 is not going to answer.
        let error = ping("127.0.0.1", 1, Duration::from_millis(300)).unwrap_err();
        assert!(matches!(error, ServerError::Connect { .. }));
    }

    #[test]
    fn varints_round_trip() {
        for value in [0i64, 1, 127, 128, 255, 300, 8191, 8192, i32::MAX as i64] {
            let mut out = Vec::new();
            put_varint(&mut out, value);
            let back = read_varint(&mut std::io::Cursor::new(out)).unwrap();
            assert_eq!(back, value & u32::MAX as i64, "{value}");
        }
        let mut negative = Vec::new();
        put_varint(&mut negative, -1);
        assert_eq!(read_varint(&mut std::io::Cursor::new(negative)).unwrap(), -1);
    }
}
