use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use base64::Engine;
use score2ebook_testkit::build_fixture;
use serde_json::{json, Value};

fn fixture_dir() -> (tempfile::TempDir, PathBuf) {
    fixture_dir_kind(score2ebook_testkit::FixtureKind::WithChords)
}

fn fixture_dir_kind(kind: score2ebook_testkit::FixtureKind) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(kind);
    let pdf = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf).unwrap();
    (dir, pdf)
}

fn config_for(source: &Path) -> PathBuf {
    source.parent().unwrap().join("config")
}

fn run_api(source: &Path, method: &str, path: &str, body: Option<&str>) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_s2e"));
    command
        .args([
            "api",
            "--source",
            source.to_str().unwrap(),
            "--method",
            method,
            "--path",
            path,
        ])
        .env("SCORE2EBOOK_CONFIG_DIR", config_for(source));
    if let Some(body) = body {
        command.args(["--body", body]);
    }
    command.output().unwrap()
}

struct ApiProcess {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    stderr: BufReader<std::process::ChildStderr>,
    stderr_lines: Vec<String>,
}

impl ApiProcess {
    fn start(source: &Path, mode: &str) -> Self {
        Self::start_with_args(source, mode, &[])
    }

    fn start_with_args(source: &Path, mode: &str, extra: &[&str]) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_s2e"));
        command
            .args(["api", "--source", source.to_str().unwrap(), "--mode", mode])
            .args(extra)
            .env("SCORE2EBOOK_CONFIG_DIR", config_for(source))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let stderr = BufReader::new(child.stderr.take().unwrap());
        Self {
            child: Some(child),
            stdin: Some(stdin),
            stdout,
            stderr,
            stderr_lines: Vec::new(),
        }
    }

    fn wait_for_editor_url(&mut self) -> String {
        loop {
            let mut line = String::new();
            let read = self.stderr.read_line(&mut line).unwrap();
            assert!(read > 0, "stderr ended before the editor URL: {:?}", self.stderr_lines);
            self.stderr_lines.push(line.clone());
            if let Some(url) = line.trim().strip_prefix("editor: ") {
                return url.to_owned();
            }
        }
    }

    fn send(&mut self, request: Value) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{request}").unwrap();
        stdin.flush().unwrap();
    }

    fn send_line(&mut self, line: &str) {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
    }

    fn receive(&mut self) -> Value {
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        serde_json::from_str(&line)
            .unwrap_or_else(|error| panic!("invalid response {line:?}: {error}"))
    }

    fn finish(mut self) -> std::process::Output {
        drop(self.stdin.take());
        let mut stdout = String::new();
        self.stdout.read_to_string(&mut stdout).unwrap();
        let mut child = self.child.take().unwrap();
        let status = child.wait().unwrap();
        let mut rest = Vec::new();
        self.stderr.read_to_end(&mut rest).unwrap();
        let mut stderr = self.stderr_lines.join("").into_bytes();
        stderr.extend_from_slice(&rest);
        std::process::Output {
            status,
            stdout: stdout.into_bytes(),
            stderr,
        }
    }
}

impl Drop for ApiProcess {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[test]
fn api_one_shot_returns_editor_metadata_after_detection() {
    let (_dir, pdf) = fixture_dir();
    let output = run_api(&pdf, "GET", "/api/meta", None);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(response["protocol"], 1);
    assert_eq!(response["id"], "request");
    assert_eq!(response["ok"], true);
    assert_eq!(response["status"], 200);
    assert_eq!(response["body"]["pages"].as_array().unwrap().len(), 1);
    assert_eq!(response["body"]["progress"]["state"], "ready");
    assert!(
        !output.stderr.is_empty(),
        "detection progress belongs on stderr"
    );
}

#[test]
fn api_one_shot_reports_router_errors_and_exits_nonzero() {
    let (_dir, pdf) = fixture_dir();
    let output = run_api(&pdf, "GET", "/api/page/99", None);
    assert!(!output.status.success());
    let response: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(response["ok"], false);
    assert_eq!(response["status"], 404);
    assert_eq!(response["error"]["code"], "http_error");
    assert_eq!(response["body"], "page not loaded");
}

#[test]
fn jsonl_requests_share_one_session() {
    let (_dir, pdf) = fixture_dir();
    let bundle = _dir.path().join("book.S2E");
    let status = Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "bundle",
            pdf.to_str().unwrap(),
            "--out",
            bundle.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status.success());

    let mut api = ApiProcess::start(&bundle, "jsonl");
    api.send(json!({
        "protocol": 1,
        "id": "meta",
        "method": "GET",
        "path": "/api/meta"
    }));
    let meta = api.receive();
    assert_eq!(meta["ok"], true);
    let mut settings = meta["body"]["settings"].clone();
    settings["target_width_px"] = json!(800);

    api.send(json!({
        "protocol": 1,
        "id": "settings",
        "method": "PUT",
        "path": "/api/settings",
        "body": settings
    }));
    assert_eq!(api.receive()["ok"], true);

    api.send(json!({
        "protocol": 1,
        "id": "meta-again",
        "method": "GET",
        "path": "/api/meta"
    }));
    let changed = api.receive();
    assert_eq!(changed["id"], "meta-again");
    assert_eq!(changed["body"]["settings"]["target_width_px"], 800);
    assert!(api.finish().status.success());
}

#[test]
fn jsonl_protocol_errors_do_not_end_the_session() {
    let (_dir, pdf) = fixture_dir();
    let mut api = ApiProcess::start(&pdf, "jsonl");
    api.send_line("not json");
    let error = api.receive();
    assert_eq!(error["ok"], false);
    assert_eq!(error["status"], 400);
    assert_eq!(error["id"], Value::Null);
    assert_eq!(error["error"]["code"], "invalid_request");

    api.send(json!({
        "protocol": 2,
        "id": "future",
        "method": "GET",
        "path": "/api/meta"
    }));
    let version = api.receive();
    assert_eq!(version["id"], "future");
    assert_eq!(version["status"], 400);

    api.send(json!({
        "protocol": 1,
        "id": "after-error",
        "method": "GET",
        "path": "/api/meta"
    }));
    assert_eq!(api.receive()["id"], "after-error");
    assert!(api.finish().status.success());
}

#[test]
fn jsonl_binary_responses_are_base64() {
    let (_dir, pdf) = fixture_dir();
    let mut api = ApiProcess::start(&pdf, "jsonl");
    api.send(json!({
        "protocol": 1,
        "id": "image",
        "method": "GET",
        "path": "/pdf/0.png"
    }));
    let response = api.receive();
    assert_eq!(response["ok"], true);
    assert_eq!(response["content_type"], "image/png");
    assert_eq!(response["encoding"], "base64");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(response["body"].as_str().unwrap())
        .unwrap();
    assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
    assert!(api.finish().status.success());
}

#[test]
fn repl_supports_aliases_errors_and_quit() {
    let (_dir, pdf) = fixture_dir();
    let mut api = ApiProcess::start(&pdf, "repl");
    api.send_line("page 99");
    api.send_line("meta");
    api.send_line("quit");
    let output = api.finish();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("page not loaded"), "{stdout}");
    assert!(stdout.contains("\"pages\""), "{stdout}");
}

#[test]
fn repl_supports_generic_requests() {
    let (_dir, pdf) = fixture_dir();
    let mut api = ApiProcess::start(&pdf, "repl");
    api.send_line("request GET /api/meta");
    api.send_line("quit");
    let output = api.finish();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("\"pages\""), "{stdout}");
}

#[test]
fn jsonl_text_edits_support_undo_and_redo() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(score2ebook_testkit::FixtureKind::WithChordsAndProse);
    let pdf = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf).unwrap();
    let bundle = dir.path().join("book.S2E");
    assert!(Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "bundle",
            pdf.to_str().unwrap(),
            "--out",
            bundle.to_str().unwrap(),
        ])
        .status()
        .unwrap()
        .success());

    let mut api = ApiProcess::start(&bundle, "jsonl");
    api.send(json!({
        "protocol": 1,
        "id": "page",
        "method": "GET",
        "path": "/api/page/0"
    }));
    let page = api.receive();
    let mut texts = page["body"]["text"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| block["text"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert!(!texts.is_empty());
    let original = texts[0].clone();
    texts[0] = "Edited by the agent".to_owned();

    api.send(json!({
        "protocol": 1,
        "id": "text",
        "method": "PUT",
        "path": "/api/page/0/text",
        "body": texts
    }));
    assert_eq!(api.receive()["ok"], true);

    api.send(json!({
        "protocol": 1,
        "id": "undo",
        "method": "POST",
        "path": "/api/page/0/undo"
    }));
    assert_eq!(api.receive()["body"]["text"][0]["text"], original);

    api.send(json!({
        "protocol": 1,
        "id": "redo",
        "method": "POST",
        "path": "/api/page/0/redo"
    }));
    assert_eq!(
        api.receive()["body"]["text"][0]["text"],
        "Edited by the agent"
    );
    assert!(api.finish().status.success());
}

#[test]
fn api_can_save_and_export_a_pdf_session() {
    let (dir, pdf) = fixture_dir();
    let bundle = dir.path().join("agent.S2E");
    let epub = dir.path().join("agent.epub");
    let cbz = dir.path().join("agent.cbz");
    let mut api = ApiProcess::start(&pdf, "jsonl");

    api.send(json!({
        "protocol": 1,
        "id": "save",
        "method": "POST",
        "path": "/api/save",
        "body": { "bundle": bundle }
    }));
    assert_eq!(api.receive()["ok"], true);
    assert!(bundle.is_file());

    for output in [&epub, &cbz] {
        api.send(json!({
            "protocol": 1,
            "id": "export",
            "method": "POST",
            "path": "/api/export",
            "body": { "output": output }
        }));
        assert_eq!(api.receive()["ok"], true);
        assert!(output.is_file());
    }
    assert!(api.finish().status.success());

    let reopened = run_api(&bundle, "GET", "/api/meta", None);
    assert!(reopened.status.success());
    let response: Value = serde_json::from_slice(&reopened.stdout).unwrap();
    assert_eq!(response["body"]["bundle"], bundle.to_str().unwrap());
}

#[test]
fn api_rejects_invalid_json_bodies_before_opening_a_session() {
    let (_dir, pdf) = fixture_dir();
    let output = run_api(&pdf, "POST", "/api/export", Some("{"));
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("invalid JSON body"));
}

#[test]
fn api_rejects_a_body_without_a_one_shot_request() {
    let (_dir, pdf) = fixture_dir();
    let output = Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args(["api", "--source", pdf.to_str().unwrap(), "--body", "{}"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--body requires --method and --path"));
}

fn http(address: &str, method: &str, path: &str, body: Option<&str>) -> (u16, String) {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    let mut stream = TcpStream::connect(address).unwrap();
    let body = body.unwrap_or("");
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: {address}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let split = response
        .find("\r\n\r\n")
        .expect("response headers");
    let head = &response[..split];
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap();
    (status, response[split + 4..].to_owned())
}

fn address_of(url: &str) -> &str {
    url.trim_start_matches("http://").split('/').next().unwrap()
}

#[test]
fn interactive_api_serves_and_shares_the_session_with_http() {
    let (_dir, pdf) =
        fixture_dir_kind(score2ebook_testkit::FixtureKind::WithChordsAndProse);

    let mut api = ApiProcess::start(&pdf, "jsonl");
    let url = api.wait_for_editor_url();
    let address = address_of(&url).to_owned();

    api.send(json!({
        "protocol": 1,
        "id": "page",
        "method": "GET",
        "path": "/api/page/0"
    }));
    let page = api.receive();
    let mut texts = page["body"]["text"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| block["text"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert!(!texts.is_empty());
    texts[0] = "Edited by the agent".to_owned();
    let before = page["body"]["revision"].clone();

    api.send(json!({
        "protocol": 1,
        "id": "text",
        "method": "PUT",
        "path": "/api/page/0/text",
        "body": texts
    }));
    let edited = api.receive();
    assert_eq!(edited["ok"], true);
    assert_ne!(edited["body"]["revision"], before);

    let (status, body) = http(&address, "GET", "/api/meta", None);
    assert_eq!(status, 200);
    let meta: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(meta["progress"]["state"], "ready");
    assert_eq!(meta["pages"][0]["revision"], edited["body"]["revision"]);

    let (status, body) = http(&address, "GET", "/api/page/0", None);
    assert_eq!(status, 200);
    let http_page: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(http_page["text"][0]["text"], "Edited by the agent");

    let presence = json!({"client": "user", "page": 0}).to_string();
    let (status, _) = http(&address, "PUT", "/api/presence", Some(&presence));
    assert_eq!(status, 200);

    api.send(json!({
        "protocol": 1,
        "id": "meta",
        "method": "GET",
        "path": "/api/meta"
    }));
    assert_eq!(api.receive()["body"]["presence"]["user"]["page"], 0);

    api.send(json!({
        "protocol": 1,
        "id": "agent-presence",
        "method": "PUT",
        "path": "/api/presence",
        "body": {"client": "agent", "page": 0}
    }));
    assert_eq!(api.receive()["ok"], true);

    let (status, body) = http(&address, "GET", "/api/meta", None);
    assert_eq!(status, 200);
    let meta: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(meta["presence"]["agent"]["page"], 0);

    let output = api.finish();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(!stdout.contains("editor:"), "{stdout}");
    for line in stdout.lines().filter(|line| !line.trim().is_empty()) {
        let _: Value = serde_json::from_str(line).unwrap_or_else(|error| panic!("{line}: {error}"));
    }
    let sessions = config_for(&pdf).join("sessions");
    assert!(
        std::fs::read_dir(&sessions).map_or(true, |mut entries| entries.next().is_none()),
        "session was not unregistered"
    );
}

#[test]
fn interactive_api_serves_before_the_first_agent_request() {
    let (_dir, pdf) = fixture_dir();
    let mut api = ApiProcess::start(&pdf, "jsonl");
    let url = api.wait_for_editor_url();
    assert!(api.stderr_lines[0].starts_with("editor: "), "{:?}", api.stderr_lines);

    let (status, body) = http(address_of(&url), "GET", "/api/meta", None);
    assert_eq!(status, 200);
    let meta: Value = serde_json::from_str(&body).unwrap();
    assert!(meta["pages"].is_array());
    assert!(meta["progress"]["state"].is_string());
    assert!(api.finish().status.success());
}

#[test]
fn interactive_api_uses_the_requested_port() {
    let (_dir, pdf) = fixture_dir();
    let reserved = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = reserved.local_addr().unwrap().port();
    drop(reserved);
    let port_text = port.to_string();
    let mut api = ApiProcess::start_with_args(&pdf, "jsonl", &["--port", &port_text]);
    let url = api.wait_for_editor_url();
    assert_eq!(url, format!("http://127.0.0.1:{port}/edit"));

    let output = Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args(["open", "--list"])
        .env("SCORE2EBOOK_CONFIG_DIR", config_for(&pdf))
        .output()
        .unwrap();
    assert!(output.status.success());
    let list = String::from_utf8_lossy(&output.stdout);
    assert!(list.contains("api"), "{list}");
    assert!(list.contains(&port.to_string()), "{list}");
    assert!(api.finish().status.success());
}

#[test]
fn interactive_api_rejects_open_and_port_in_one_shot_mode() {
    let (_dir, pdf) = fixture_dir();
    for (flag, value) in [("--open", None), ("--port", Some("0"))] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_s2e"));
        command
            .args([
                "api",
                "--source",
                pdf.to_str().unwrap(),
                "--method",
                "GET",
                "--path",
                "/api/meta",
                flag,
            ])
            .env("SCORE2EBOOK_CONFIG_DIR", config_for(&pdf));
        if let Some(value) = value {
            command.arg(value);
        }
        let output = command.output().unwrap();
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(flag), "{stderr}");
    }
}

#[test]
fn repl_presence_alias_reports_the_agent_page() {
    let (_dir, pdf) = fixture_dir();
    let mut api = ApiProcess::start(&pdf, "repl");
    api.send_line("presence 0");
    api.send_line("meta");
    api.send_line("quit");
    let output = api.finish();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("\"presence\""), "{stdout}");
    assert!(stdout.contains("\"agent\""), "{stdout}");
    assert!(stdout.contains("\"page\": 0"), "{stdout}");
}

fn read_ws_json(stream: &mut std::net::TcpStream) -> Value {
    loop {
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
        if opcode == 0x1 {
            return serde_json::from_slice(&payload).unwrap();
        }
    }
}

fn read_ws_type(stream: &mut std::net::TcpStream, kind: &str) -> Value {
    for _ in 0..8 {
        let event = read_ws_json(stream);
        if event["type"] == kind {
            return event;
        }
    }
    panic!("websocket did not deliver {kind}");
}

fn connect_ws(address: &str) -> std::net::TcpStream {
    let mut stream = std::net::TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(std::time::Duration::from_secs(3)))
        .unwrap();
    write!(
        stream,
        "GET /ws HTTP/1.1\r\nHost: {address}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    )
    .unwrap();
    let mut bytes = Vec::new();
    let mut byte = [0u8; 1];
    while !bytes.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).unwrap();
        bytes.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&bytes);
    assert!(head.starts_with("HTTP/1.1 101"), "{head}");
    stream
}

#[test]
fn live_session_pushes_page_and_presence_changes_over_websocket() {
    let (_dir, pdf) =
        fixture_dir_kind(score2ebook_testkit::FixtureKind::WithChordsAndProse);
    let mut api = ApiProcess::start(&pdf, "jsonl");
    let url = api.wait_for_editor_url();
    let address = address_of(&url).to_owned();

    let mut ws = connect_ws(&address);
    assert_eq!(read_ws_json(&mut ws)["type"], "hello");

    api.send(json!({
        "protocol": 1,
        "id": "page",
        "method": "GET",
        "path": "/api/page/0"
    }));
    let page = api.receive();
    let mut texts = page["body"]["text"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| block["text"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    texts[0] = "Edited over websocket test".to_owned();
    api.send(json!({
        "protocol": 1,
        "id": "text",
        "method": "PUT",
        "path": "/api/page/0/text",
        "body": texts
    }));
    let edited = api.receive();
    assert_eq!(edited["ok"], true);
    let revision = edited["body"]["revision"].clone();
    let event = read_ws_type(&mut ws, "page-changed");
    assert_eq!(event["page"], 0);
    assert_eq!(event["revision"], revision);
    assert_eq!(event["review"], false);

    let presence = json!({"client": "agent", "page": 0}).to_string();
    let (status, _) = http(&address, "PUT", "/api/presence", Some(&presence));
    assert_eq!(status, 200);
    let event = read_ws_type(&mut ws, "presence-changed");
    assert_eq!(event["presence"]["agent"]["page"], 0);
    assert!(event["presence"].get("user").is_some());

    let (status, body) = http(&address, "POST", "/api/review/resolve", Some("{}"));
    assert_eq!(status, 200);
    let _: Value = serde_json::from_str(&body).unwrap();
    let event = read_ws_type(&mut ws, "review-changed");
    assert!(event.get("page").is_none());
    assert!(event["unresolved"].is_u64());

    let (status, body) = http(&address, "GET", "/api/meta", None);
    assert_eq!(status, 200);
    let meta: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(meta["progress"]["state"], "ready");
    api.send(json!({
        "protocol": 1,
        "id": "meta",
        "method": "GET",
        "path": "/api/meta"
    }));
    assert_eq!(api.receive()["ok"], true);

    drop(ws);
    let output = api.finish();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(!stdout.contains("page-changed"), "{stdout}");
    assert!(!stdout.contains("presence-changed"), "{stdout}");
}
