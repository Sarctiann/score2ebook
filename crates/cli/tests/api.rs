use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use base64::Engine;
use score2ebook_testkit::build_fixture;
use serde_json::{json, Value};

fn fixture_dir() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(score2ebook_testkit::FixtureKind::WithChords);
    let pdf = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf).unwrap();
    (dir, pdf)
}

fn run_api(source: &Path, method: &str, path: &str, body: Option<&str>) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_s2e"));
    command.args([
        "api",
        "--source",
        source.to_str().unwrap(),
        "--method",
        method,
        "--path",
        path,
    ]);
    if let Some(body) = body {
        command.args(["--body", body]);
    }
    command.output().unwrap()
}

struct ApiProcess {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
}

impl ApiProcess {
    fn start(source: &Path, mode: &str) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_s2e"))
            .args(["api", "--source", source.to_str().unwrap(), "--mode", mode])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child: Some(child),
            stdin: Some(stdin),
            stdout,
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
        let mut stderr = Vec::new();
        child
            .stderr
            .take()
            .unwrap()
            .read_to_end(&mut stderr)
            .unwrap();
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
