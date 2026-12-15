use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

use score2ebook_ui::http;
use score2ebook_ui::response::Response;

fn raw_get(addr: SocketAddr, path: &str) -> (u16, Vec<u8>) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    let split = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("response headers");
    let head = String::from_utf8_lossy(&response[..split]);
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap();
    (status, response[split + 4..].to_vec())
}

#[test]
fn a_slow_connection_does_not_block_another_client() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let server = http::Server::start(listener).unwrap();
    let client = server.client();
    let shutdown = server.shutdown_handle();
    let handle = std::thread::spawn(move || {
        server.run(|_, _, _, _| Response::json(serde_json::json!({ "ok": true })))
    });

    let mut slow = TcpStream::connect(addr).unwrap();
    slow.write_all(b"GET /api/meta HTTP/1.1\r\n").unwrap();

    let started = Instant::now();
    let (status, body) = raw_get(addr, "/api/meta");
    assert_eq!(status, 200);
    assert_eq!(body, br#"{"ok":true}"#);
    assert!(started.elapsed() < Duration::from_secs(1));

    let response = client.request("GET", "/api/meta", &[]).unwrap();
    assert_eq!(response.status, 200);
    assert_eq!(response.body, br#"{"ok":true}"#);

    drop(slow);
    shutdown.shutdown();
    handle.join().unwrap().unwrap();
}

#[test]
fn client_and_http_share_one_handler_state() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let server = http::Server::start(listener).unwrap();
    let client = server.client();
    let shutdown = server.shutdown_handle();
    let handle = std::thread::spawn(move || {
        let mut count = 0;
        server.run(move |_, _, _, _| {
            count += 1;
            Response::json(serde_json::json!({ "count": count }))
        })
    });

    let (_, body) = raw_get(addr, "/api/meta");
    let first: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(first["count"], 1);

    let response = client.request("GET", "/api/meta", &[]).unwrap();
    let second: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(second["count"], 2);

    shutdown.shutdown();
    handle.join().unwrap().unwrap();
}

#[test]
fn shutdown_stops_the_owner_loop() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let server = http::Server::start(listener).unwrap();
    let shutdown = server.shutdown_handle();
    let handle = std::thread::spawn(move || server.run(|_, _, _, _| Response::text(200, "ok")));
    shutdown.shutdown();
    handle.join().unwrap().unwrap();
}

fn read_http_head(stream: &mut TcpStream) -> String {
    let mut bytes = Vec::new();
    let mut byte = [0u8; 1];
    while !bytes.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).unwrap();
        bytes.push(byte[0]);
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn websocket_connect(addr: SocketAddr, path: &str) -> (TcpStream, String) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    )
    .unwrap();
    let head = read_http_head(&mut stream);
    (stream, head)
}

fn read_server_frame(stream: &mut TcpStream) -> (u8, Vec<u8>) {
    let mut head = [0u8; 2];
    stream.read_exact(&mut head).unwrap();
    let opcode = head[0] & 0x0F;
    let mut length = (head[1] & 0x7F) as usize;
    if length == 126 {
        let mut bytes = [0u8; 2];
        stream.read_exact(&mut bytes).unwrap();
        length = u16::from_be_bytes(bytes) as usize;
    } else if length == 127 {
        let mut bytes = [0u8; 8];
        stream.read_exact(&mut bytes).unwrap();
        length = u64::from_be_bytes(bytes) as usize;
    }
    let mut payload = vec![0u8; length];
    stream.read_exact(&mut payload).unwrap();
    (opcode, payload)
}

fn read_server_json(stream: &mut TcpStream) -> serde_json::Value {
    loop {
        let (opcode, payload) = read_server_frame(stream);
        if opcode == 0x1 {
            return serde_json::from_slice(&payload).unwrap();
        }
    }
}

#[test]
fn websocket_upgrade_returns_101_and_hello() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let server = http::Server::start(listener).unwrap();
    let shutdown = server.shutdown_handle();
    let handle = std::thread::spawn(move || {
        server.run(|_, _, _, _| Response::json(serde_json::json!({ "ok": true })))
    });

    let (mut stream, head) = websocket_connect(addr, "/ws");
    assert!(head.starts_with("HTTP/1.1 101"), "{head}");
    assert!(
        head.to_ascii_lowercase()
            .contains("sec-websocket-accept: s3pplmbitxaq9kygzzhzrbk+xoo="),
        "{head}"
    );
    let hello = read_server_json(&mut stream);
    assert_eq!(hello["type"], "hello");
    assert_eq!(hello["protocol"], 1);

    drop(stream);
    shutdown.shutdown();
    handle.join().unwrap().unwrap();
}

#[test]
fn non_upgrade_ws_request_still_uses_http_handler() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let server = http::Server::start(listener).unwrap();
    let shutdown = server.shutdown_handle();
    let handle = std::thread::spawn(move || {
        server.run(|_, _, _, _| Response::json(serde_json::json!({ "ok": true })))
    });

    let (status, body) = raw_get(addr, "/ws");
    assert_eq!(status, 200);
    assert_eq!(body, br#"{"ok":true}"#);

    shutdown.shutdown();
    handle.join().unwrap().unwrap();
}

#[test]
fn broadcaster_reaches_upgraded_websocket_client() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let server = http::Server::start(listener).unwrap();
    let broadcaster = server.broadcaster();
    let shutdown = server.shutdown_handle();
    let handle = std::thread::spawn(move || {
        server.run(|_, _, _, _| Response::json(serde_json::json!({ "ok": true })))
    });

    let (mut stream, _) = websocket_connect(addr, "/ws");
    assert_eq!(read_server_json(&mut stream)["type"], "hello");
    broadcaster.broadcast_json(&serde_json::json!({
        "type": "page-changed",
        "page": 0,
        "revision": 1,
        "review": false
    }));
    let event = read_server_json(&mut stream);
    assert_eq!(event["type"], "page-changed");
    assert_eq!(event["page"], 0);
    assert_eq!(event["revision"], 1);

    drop(stream);
    shutdown.shutdown();
    handle.join().unwrap().unwrap();
}

#[test]
fn a_stalled_websocket_client_does_not_block_http_requests() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let server = http::Server::start(listener).unwrap();
    let broadcaster = server.broadcaster();
    let shutdown = server.shutdown_handle();
    let handle = std::thread::spawn(move || {
        server.run(|_, _, _, _| Response::json(serde_json::json!({ "ok": true })))
    });

    let (stream, _) = websocket_connect(addr, "/ws");
    for _ in 0..200 {
        broadcaster.broadcast_json(&serde_json::json!({
            "type": "page-changed",
            "payload": "x".repeat(4096)
        }));
    }
    let (status, body) = raw_get(addr, "/api/meta");
    assert_eq!(status, 200);
    assert_eq!(body, br#"{"ok":true}"#);

    drop(stream);
    shutdown.shutdown();
    handle.join().unwrap().unwrap();
}

#[test]
fn server_passes_the_client_header_to_the_handler() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let server = http::Server::start(listener).unwrap();
    let shutdown = server.shutdown_handle();
    let handle = std::thread::spawn(move || {
        server.run(|_, _, _, client| {
            Response::json(serde_json::json!({ "client": client }))
        })
    });

    let mut stream = TcpStream::connect(addr).unwrap();
    write!(
        stream,
        "GET /api/client HTTP/1.1\r\nHost: {addr}\r\nX-S2E-Client: user\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let body = response.split_once("\r\n\r\n").unwrap().1;
    let value: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(value["client"], "user");

    shutdown.shutdown();
    handle.join().unwrap().unwrap();
}

#[test]
fn in_process_client_identifies_as_api() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let server = http::Server::start(listener).unwrap();
    let client = server.client();
    let shutdown = server.shutdown_handle();
    let handle = std::thread::spawn(move || {
        server.run(|_, _, _, client| {
            Response::json(serde_json::json!({ "client": client }))
        })
    });
    let response = client.request("GET", "/api/meta", &[]).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(value["client"], "api");

    shutdown.shutdown();
    handle.join().unwrap().unwrap();
}
