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
        server.run(|_, _, _| Response::json(serde_json::json!({ "ok": true })))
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
        server.run(move |_, _, _| {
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
    let handle = std::thread::spawn(move || server.run(|_, _, _| Response::text(200, "ok")));
    shutdown.shutdown();
    handle.join().unwrap().unwrap();
}
