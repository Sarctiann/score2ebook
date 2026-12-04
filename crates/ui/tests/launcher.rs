use std::io::{Read, Write};
use std::net::TcpStream;

use score2ebook_ui::launcher::Launcher;

fn fixture_bytes() -> Vec<u8> {
    let fixture = score2ebook_testkit::build_fixture(score2ebook_testkit::FixtureKind::WithChords);
    std::fs::read(fixture.path()).unwrap()
}

fn get(port: u16, path: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let status = response.split_whitespace().nth(1).unwrap().parse().unwrap();
    let body = response
        .split_once("\r\n\r\n")
        .map_or(String::new(), |(_, body)| body.to_owned());
    (status, body)
}

#[test]
fn upload_starts_a_session_server() {
    let mut launcher = Launcher::new(false);
    let response = launcher.respond("POST", "/api/open?name=book.pdf&pages=", &fixture_bytes());
    assert_eq!(response.status, 200);
    let value: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    let url = value["url"].as_str().unwrap();
    assert!(url.ends_with("/edit"));
    let port: u16 = url
        .strip_prefix("http://127.0.0.1:")
        .unwrap()
        .split('/')
        .next()
        .unwrap()
        .parse()
        .unwrap();

    let (status, body) = get(port, "/api/meta");
    assert_eq!(status, 200);
    let meta: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert!(meta["project"].is_null());
    assert!(meta["output"].is_null());
    assert!(meta["source"].as_str().unwrap().ends_with("book.pdf"));
    assert_eq!(meta["pages"].as_array().unwrap().len(), 1);
}

#[test]
fn a_native_path_starts_a_session_server() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = dir.path().join("book.pdf");
    std::fs::write(&pdf, fixture_bytes()).unwrap();
    let mut launcher = Launcher::new(true);
    let request = format!("/api/open-path?path={}&pages=", pdf.to_str().unwrap());
    let response = launcher.respond("POST", &request, &[]);
    assert_eq!(response.status, 200);
    let value: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    let url = value["url"].as_str().unwrap();
    assert!(url.ends_with("/edit?shell=tauri"));
    let port: u16 = url
        .strip_prefix("http://127.0.0.1:")
        .unwrap()
        .split('/')
        .next()
        .unwrap()
        .parse()
        .unwrap();

    let (status, body) = get(port, "/api/meta");
    assert_eq!(status, 200);
    let meta: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert!(meta["source"].as_str().unwrap().ends_with("book.pdf"));
    assert!(meta["project"].is_null());
}

#[test]
fn upload_rejects_an_unknown_extension() {
    let mut launcher = Launcher::new(false);
    let response = launcher.respond("POST", "/api/open?name=book.txt", &fixture_bytes());
    assert_eq!(response.status, 400);
    assert!(String::from_utf8_lossy(&response.body).contains("PDF"));
}

#[test]
fn upload_rejects_an_empty_body() {
    let mut launcher = Launcher::new(false);
    let response = launcher.respond("POST", "/api/open?name=book.pdf", &[]);
    assert_eq!(response.status, 400);
}
