//! Minimal RFC 6455 WebSocket server for shared-session notifications.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine;
use sha1::{Digest, Sha1};

const MAX_FRAME_BYTES: usize = 64 * 1024;
const PING_INTERVAL: Duration = Duration::from_secs(20);

#[derive(Clone)]
pub struct Broadcaster {
    inner: Arc<Mutex<HashMap<u64, Sender<Outbound>>>>,
    next_id: Arc<AtomicU64>,
}

pub enum Outbound {
    Text(String),
    Ping(Vec<u8>),
    Pong(Vec<u8>),
    Close,
}

impl Broadcaster {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(HashMap::new())),
            next_id: Arc::new(AtomicU64::new(1)),
        }
    }

    pub fn broadcast_json(&self, value: &serde_json::Value) {
        let text = value.to_string();
        let mut subscribers = match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        subscribers.retain(|_, sender| sender.send(Outbound::Text(text.clone())).is_ok());
    }

    fn subscribe(&self, sender: Sender<Outbound>) -> u64 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let mut subscribers = match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        subscribers.insert(id, sender);
        id
    }

    fn unsubscribe(&self, id: u64) {
        let mut subscribers = match self.inner.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        subscribers.remove(&id);
    }
}

pub fn accept_key(key: &str) -> String {
    let mut hasher = Sha1::new();
    hasher.update(key.trim().as_bytes());
    hasher.update(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    base64::engine::general_purpose::STANDARD.encode(hasher.finalize())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Opcode {
    Continuation,
    Text,
    Binary,
    Close,
    Ping,
    Pong,
}

impl Opcode {
    fn from_u8(value: u8) -> Result<Self> {
        Ok(match value {
            0x0 => Self::Continuation,
            0x1 => Self::Text,
            0x2 => Self::Binary,
            0x8 => Self::Close,
            0x9 => Self::Ping,
            0xA => Self::Pong,
            other => bail!("unsupported websocket opcode {other:#x}"),
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Frame {
    opcode: Opcode,
    payload: Vec<u8>,
}

fn read_frame<R: Read>(reader: &mut R) -> Result<Option<Frame>> {
    let mut first = [0u8; 1];
    let read = reader.read(&mut first).context("reading websocket frame")?;
    if read == 0 {
        return Ok(None);
    }
    let mut second = [0u8; 1];
    reader
        .read_exact(&mut second)
        .context("reading websocket frame header")?;
    if first[0] & 0x70 != 0 {
        bail!("unsupported websocket extension bits");
    }
    let opcode = Opcode::from_u8(first[0] & 0x0F)?;
    if opcode == Opcode::Binary || opcode == Opcode::Continuation {
        bail!("unsupported websocket opcode");
    }
    let masked = second[0] & 0x80 != 0;
    if !masked {
        bail!("client websocket frames must be masked");
    }
    let mut length = (second[0] & 0x7F) as u64;
    if length == 126 {
        let mut bytes = [0u8; 2];
        reader.read_exact(&mut bytes)?;
        length = u16::from_be_bytes(bytes) as u64;
    } else if length == 127 {
        let mut bytes = [0u8; 8];
        reader.read_exact(&mut bytes)?;
        length = u64::from_be_bytes(bytes);
    }
    if length > MAX_FRAME_BYTES as u64 {
        bail!("websocket frame too large");
    }
    let mut mask = [0u8; 4];
    reader.read_exact(&mut mask)?;
    let mut payload = vec![0u8; length as usize];
    reader.read_exact(&mut payload)?;
    for (index, byte) in payload.iter_mut().enumerate() {
        *byte ^= mask[index % 4];
    }
    Ok(Some(Frame { opcode, payload }))
}

fn make_frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0x80 | opcode];
    let length = payload.len();
    if length < 126 {
        out.push(length as u8);
    } else if length <= u16::MAX as usize {
        out.push(126);
        out.extend_from_slice(&(length as u16).to_be_bytes());
    } else {
        out.push(127);
        out.extend_from_slice(&(length as u64).to_be_bytes());
    }
    out.extend_from_slice(payload);
    out
}

fn write_frame(stream: &mut TcpStream, opcode: u8, payload: &[u8]) -> Result<()> {
    stream.write_all(&make_frame(opcode, payload))?;
    stream.flush()?;
    Ok(())
}

fn writer_loop(mut stream: TcpStream, receiver: mpsc::Receiver<Outbound>) {
    if write_frame(&mut stream, 0x1, br#"{"type":"hello","protocol":1}"#).is_err() {
        return;
    }
    loop {
        match receiver.recv_timeout(PING_INTERVAL) {
            Ok(Outbound::Text(text)) => {
                if write_frame(&mut stream, 0x1, text.as_bytes()).is_err() {
                    break;
                }
            }
            Ok(Outbound::Ping(payload)) => {
                if write_frame(&mut stream, 0x9, &payload).is_err() {
                    break;
                }
            }
            Ok(Outbound::Pong(payload)) => {
                if write_frame(&mut stream, 0xA, &payload).is_err() {
                    break;
                }
            }
            Ok(Outbound::Close) => {
                let _ = write_frame(&mut stream, 0x8, &[]);
                break;
            }
            Err(RecvTimeoutError::Timeout) => {
                if write_frame(&mut stream, 0x9, &[]).is_err() {
                    break;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

pub(crate) fn handle_upgrade(
    mut stream: TcpStream,
    key: &str,
    broadcaster: Broadcaster,
) -> Result<()> {
    let accept = accept_key(key);
    let response = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    let mut writer_stream = stream.try_clone().context("cloning websocket stream")?;
    writer_stream.write_all(response.as_bytes())?;
    writer_stream.flush()?;
    drop(writer_stream);

    let (sender, receiver) = mpsc::channel();
    let id = broadcaster.subscribe(sender.clone());
    let writer_stream = stream.try_clone().context("cloning websocket stream")?;
    let writer = std::thread::spawn(move || writer_loop(writer_stream, receiver));

    let result = loop {
        match read_frame(&mut stream) {
            Ok(Some(frame)) => match frame.opcode {
                Opcode::Text => {
                    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&frame.payload) {
                        if value.get("type").and_then(serde_json::Value::as_str) == Some("ping") {
                            let _ = sender.send(Outbound::Text(
                                r#"{"type":"pong","protocol":1}"#.to_owned(),
                            ));
                        }
                    }
                }
                Opcode::Ping => {
                    let _ = sender.send(Outbound::Pong(frame.payload));
                }
                Opcode::Pong => {}
                Opcode::Close => {
                    let _ = sender.send(Outbound::Close);
                    break Ok(());
                }
                _ => {}
            },
            Ok(None) => break Ok(()),
            Err(error) => {
                let _ = sender.send(Outbound::Close);
                break Err(error.context("reading websocket frame"));
            }
        }
    };

    broadcaster.unsubscribe(id);
    let _ = sender.send(Outbound::Close);
    drop(sender);
    let _ = writer.join();
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::mpsc;
    use std::time::Duration;

    fn masked_frame(opcode: u8, payload: &[u8], mask: [u8; 4]) -> Vec<u8> {
        let mut out = vec![0x80 | opcode];
        let len = payload.len();
        if len < 126 {
            out.push(0x80 | len as u8);
        } else {
            out.push(0x80 | 126);
            out.extend_from_slice(&(len as u16).to_be_bytes());
        }
        out.extend_from_slice(&mask);
        out.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        out
    }

    #[test]
    fn accept_key_matches_rfc_example() {
        assert_eq!(
            accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn masked_client_text_frame_decodes_and_server_frame_encodes() {
        let payload = br#"{"type":"ping"}"#;
        let masked = masked_frame(0x1, payload, [1, 2, 3, 4]);
        let mut cursor = Cursor::new(masked);
        let frame = read_frame(&mut cursor).unwrap().expect("a frame");
        assert_eq!(frame.opcode, Opcode::Text);
        assert_eq!(frame.payload, payload);

        let server = make_frame(0x1, b"hi");
        assert_eq!(server[0], 0x81);
        assert_eq!(server[1], 2);
        assert_eq!(&server[2..], b"hi");
    }

    #[test]
    fn ping_pong_close_frames_are_handled() {
        let mut cursor = Cursor::new(masked_frame(0x9, b"hi", [4, 3, 2, 1]));
        let ping = read_frame(&mut cursor).unwrap().unwrap();
        assert_eq!(ping.opcode, Opcode::Ping);
        assert_eq!(ping.payload, b"hi");
        assert_eq!(make_frame(0xA, b"hi")[0], 0x8A);

        let mut cursor = Cursor::new(masked_frame(0x8, &[], [0; 4]));
        let close = read_frame(&mut cursor).unwrap().unwrap();
        assert_eq!(close.opcode, Opcode::Close);
    }

    #[test]
    fn oversized_and_binary_frames_are_rejected_without_panicking() {
        let mut oversized = vec![0x81, 0x80 | 127];
        oversized.extend_from_slice(&(1_000_000u64).to_be_bytes());
        oversized.extend_from_slice(&[0; 4]);
        let mut cursor = Cursor::new(oversized);
        assert!(read_frame(&mut cursor).is_err());

        let mut cursor = Cursor::new(masked_frame(0x2, b"bytes", [1, 2, 3, 4]));
        assert!(read_frame(&mut cursor).is_err());

        let mut cursor = Cursor::new(vec![0x81, 0x02, b'h', b'i']);
        assert!(read_frame(&mut cursor).is_err());
    }

    #[test]
    fn broadcaster_fans_out_json_to_all_subscribers() {
        let broadcaster = Broadcaster::new();
        let (tx1, rx1) = mpsc::channel();
        let (tx2, rx2) = mpsc::channel();
        let id1 = broadcaster.subscribe(tx1);
        let _id2 = broadcaster.subscribe(tx2);
        broadcaster.broadcast_json(&serde_json::json!({ "type": "hello" }));

        let msg = rx1.recv_timeout(Duration::from_millis(200)).unwrap();
        match msg {
            Outbound::Text(text) => {
                let value: serde_json::Value = serde_json::from_str(&text).unwrap();
                assert_eq!(value["type"], "hello");
            }
            _ => panic!("expected text"),
        }
        let msg2 = rx2.recv_timeout(Duration::from_millis(200));
        assert!(msg2.is_ok());
        drop(rx1);
        broadcaster.unsubscribe(id1);
        broadcaster.broadcast_json(&serde_json::json!({ "type": "hello" }));
        assert!(rx2.recv_timeout(Duration::from_millis(200)).is_ok());
    }
}
