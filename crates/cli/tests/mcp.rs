use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};

use score2ebook_core::bundle::read_bundle;
use score2ebook_testkit::{build_fixture, FixtureKind};
use serde_json::{json, Value};

#[test]
fn cli_mcp_serves_discover_over_stdio() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_s2e"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    writeln!(
        stdin,
        r#"{{"jsonrpc":"2.0","id":"discover","method":"server/discover","params":{{}}}}"#
    )
    .unwrap();
    stdin.flush().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    let response: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(response["id"], "discover");
    assert_eq!(response["result"]["resultType"], "complete");
    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success(), "{status:?}");
}

#[test]
fn help_lists_mcp_subcommand() {
    let output = Command::new(env!("CARGO_BIN_EXE_s2e"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("mcp"), "{stdout}");
}

struct ApiSession {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stderr: BufReader<ChildStderr>,
    stderr_lines: Vec<String>,
    address: String,
}

impl ApiSession {
    fn start(source: &Path, config: &Path) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_s2e"));
        command
            .args([
                "api",
                "--source",
                source.to_str().unwrap(),
                "--mode",
                "jsonl",
            ])
            .env("SCORE2EBOOK_CONFIG_DIR", config)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let stdin = child.stdin.take().unwrap();
        let stderr = BufReader::new(child.stderr.take().unwrap());
        let mut session = Self {
            child: Some(child),
            stdin: Some(stdin),
            stderr,
            stderr_lines: Vec::new(),
            address: String::new(),
        };
        session.address = session.wait_for_editor_address();
        session
    }

    fn wait_for_editor_address(&mut self) -> String {
        loop {
            let mut line = String::new();
            let read = self.stderr.read_line(&mut line).unwrap();
            assert!(
                read > 0,
                "stderr ended before the editor URL: {:?}",
                self.stderr_lines
            );
            self.stderr_lines.push(line.clone());
            if let Some(url) = line.trim().strip_prefix("editor: ") {
                let address = url
                    .trim_start_matches("http://")
                    .split('/')
                    .next()
                    .unwrap()
                    .to_owned();
                return address;
            }
        }
    }

    fn port(&self) -> u16 {
        self.address.rsplit(':').next().unwrap().parse().unwrap()
    }

    fn finish(mut self) -> std::process::Output {
        drop(self.stdin.take());
        let mut child = self.child.take().unwrap();
        let status = child.wait().unwrap();
        let mut rest = Vec::new();
        self.stderr.read_to_end(&mut rest).unwrap();
        let mut stderr = self.stderr_lines.join("").into_bytes();
        stderr.extend_from_slice(&rest);
        std::process::Output {
            status,
            stdout: Vec::new(),
            stderr,
        }
    }
}

impl Drop for ApiSession {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct McpProcess {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    stderr: Option<std::process::ChildStderr>,
    next_id: u64,
}

impl McpProcess {
    fn start(config: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_s2e"))
            .arg("mcp")
            .env("SCORE2EBOOK_CONFIG_DIR", config)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let stderr = child.stderr.take();
        Self {
            child: Some(child),
            stdin: Some(stdin),
            stdout,
            stderr,
            next_id: 1,
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let line = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        {
            let stdin = self.stdin.as_mut().unwrap();
            writeln!(stdin, "{line}").unwrap();
            stdin.flush().unwrap();
        }
        let mut response_line = String::new();
        let read = self.stdout.read_line(&mut response_line).unwrap();
        assert!(read > 0, "mcp stdout closed before response to {method}");
        let response: Value = serde_json::from_str(&response_line)
            .unwrap_or_else(|error| panic!("non-protocol stdout line {response_line:?}: {error}"));
        assert_eq!(response["jsonrpc"], "2.0");
        assert_eq!(response["id"], id, "{response}");
        response
    }

    fn tool_raw(&mut self, name: &str, arguments: Value) -> Value {
        let response = self.request(
            "tools/call",
            json!({"name": name, "arguments": arguments}),
        );
        assert!(
            response.get("error").is_none(),
            "tool {name} protocol error: {response}"
        );
        response["result"].clone()
    }

    fn tool(&mut self, name: &str, arguments: Value) -> Value {
        let result = self.tool_raw(name, arguments);
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("tool {name} returned no text: {result}"));
        assert_ne!(result["isError"], true, "tool {name} failed: {text}");
        serde_json::from_str(text)
            .unwrap_or_else(|error| panic!("tool {name} returned non-JSON text {text:?}: {error}"))
    }

    fn finish(mut self) -> (std::process::ExitStatus, String, String) {
        drop(self.stdin.take());
        let mut rest = String::new();
        self.stdout.read_to_string(&mut rest).unwrap();
        let mut child = self.child.take().unwrap();
        let status = child.wait().unwrap();
        let mut stderr = String::new();
        if let Some(mut pipe) = self.stderr.take() {
            pipe.read_to_string(&mut stderr).unwrap();
        }
        (status, rest, stderr)
    }
}

impl Drop for McpProcess {
    fn drop(&mut self) {
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn http_request(
    address: &str,
    method: &str,
    path: &str,
    body: Option<&str>,
    client: Option<&str>,
) -> (u16, String) {
    let mut stream = TcpStream::connect(address).unwrap();
    let payload = body.unwrap_or("");
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nContent-Length: {}\r\n",
        payload.len()
    );
    if let Some(client) = client {
        request.push_str(&format!("X-S2E-Client: {client}\r\n"));
    }
    if !payload.is_empty() {
        request.push_str("Content-Type: application/json\r\n");
    }
    request.push_str("\r\n");
    request.push_str(payload);
    write!(stream, "{request}").unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let split = response.find("\r\n\r\n").expect("response headers");
    let status = response[..split]
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap();
    (status, response[split + 4..].to_owned())
}

fn http_get(address: &str, path: &str) -> (u16, String) {
    http_request(address, "GET", path, None, None)
}

fn fixture_pdf(kind: FixtureKind) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(kind);
    let pdf = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf).unwrap();
    (dir, pdf)
}

#[test]
fn mcp_connects_to_live_session_and_exposes_editing_tools() {
    let (dir, pdf) = fixture_pdf(FixtureKind::VectorDiagram);
    let config = dir.path().join("config");
    let bundle = dir.path().join("book.S2E");
    let epub = dir.path().join("book.epub");

    let save_body = json!({"bundle": bundle}).to_string();
    let output = Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "api",
            "--source",
            pdf.to_str().unwrap(),
            "--method",
            "POST",
            "--path",
            "/api/save",
            "--body",
            &save_body,
        ])
        .env("SCORE2EBOOK_CONFIG_DIR", &config)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "preparing bundle failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(bundle.is_file());

    let api = ApiSession::start(&bundle, &config);
    let port = api.port();
    let address = api.address.clone();
    let mut mcp = McpProcess::start(&config);

    let sessions = mcp.tool("sessions_list", json!({}));
    let entries = sessions["sessions"].as_array().unwrap();
    let entry = entries
        .iter()
        .find(|entry| entry["port"] == port)
        .unwrap_or_else(|| panic!("session {port} missing from {sessions}"));
    assert_eq!(entry["kind"], "api");
    assert!(entry["url"].as_str().unwrap().contains(&port.to_string()));
    assert!(entry["source"]
        .as_str()
        .unwrap()
        .ends_with("book.S2E"));
    assert!(entry["started_at"].as_u64().is_some());

    let summary = mcp.tool("connect", json!({"port": port}));
    assert_eq!(summary["port"], port);
    assert!(summary["pages"].as_u64().unwrap() >= 1);
    assert!(summary["bundle"].as_str().unwrap().ends_with("book.S2E"));
    assert!(summary["unresolved"].as_u64().is_some());
    assert!(summary.get("progress").is_some());

    let meta = mcp.tool("get_meta", json!({}));
    let page_count = meta["pages"].as_array().unwrap().len();
    assert_eq!(summary["pages"].as_u64().unwrap(), page_count as u64);

    let page = mcp.tool("get_page", json!({"page": 0}));
    assert_eq!(page["page"], 0);
    let texts: Vec<String> = page["text"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| block["text"].as_str().unwrap().to_owned())
        .collect();
    assert!(!texts.is_empty());
    assert!(!texts[0].contains("Edited via MCP."));
    let meta = mcp.tool("get_meta", json!({}));
    assert_eq!(meta["presence"]["agent"]["page"], 0);

    let mut edited = texts.clone();
    edited[0].push_str(" Edited via MCP.");
    let updated = mcp.tool("update_text", json!({"page": 0, "texts": edited}));
    assert_eq!(updated["text"][0]["text"], edited[0].as_str());
    let (status, body) = http_get(&address, "/api/page/0");
    assert_eq!(status, 200);
    let live: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(live["text"][0]["text"], edited[0].as_str());

    let review = mcp.tool("get_review", json!({}));
    assert!(review.is_array());
    assert!(
        review
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["page"] == 0 && !item["findings"].as_array().unwrap().is_empty()),
        "fixture should have a finding: {review}"
    );
    let marked = mcp.tool("set_review", json!({"page": 0, "status": "resolved"}));
    assert_eq!(marked["page"], 0);
    assert_eq!(marked["status"], "resolved");
    let resolved = mcp.tool("resolve_review", json!({}));
    assert!(resolved.is_array());

    let saved = mcp.tool("save", json!({}));
    assert_eq!(saved["path"], bundle.to_string_lossy().as_ref());
    let exported = mcp.tool("export", json!({"output": epub}));
    assert_eq!(exported["output"], epub.to_string_lossy().as_ref());
    assert!(epub.is_file());
    assert!(std::fs::metadata(&epub).unwrap().len() > 0);

    let dead_port = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        port
    };
    let failed = mcp.tool_raw("connect", json!({"port": dead_port}));
    assert_eq!(failed["isError"], true, "{failed}");
    let message = failed["content"][0]["text"].as_str().unwrap();
    assert!(message.contains(&dead_port.to_string()), "{message}");
    // A failed connect must not switch away from the active session.
    let meta = mcp.tool("get_meta", json!({}));
    assert_eq!(meta["pages"].as_array().unwrap().len(), page_count);

    let (status, rest, stderr) = mcp.finish();
    assert!(status.success(), "{status:?} stderr: {stderr}");
    assert!(rest.is_empty(), "stray stdout after closing stdin: {rest:?}");
    let _ = api.finish();
}


#[test]
fn mcp_reports_external_changes_before_executing_tools() {
    let (dir, pdf) = fixture_pdf(FixtureKind::VectorDiagram);
    let config = dir.path().join("config");
    let bundle = dir.path().join("book.S2E");
    let save_body = json!({"bundle": bundle}).to_string();
    let output = Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "api",
            "--source",
            pdf.to_str().unwrap(),
            "--method",
            "POST",
            "--path",
            "/api/save",
            "--body",
            &save_body,
        ])
        .env("SCORE2EBOOK_CONFIG_DIR", &config)
        .output()
        .unwrap();
    assert!(output.status.success());
    let api = ApiSession::start(&bundle, &config);
    let port = api.port();
    let address = api.address.clone();
    let mut mcp = McpProcess::start(&config);

    let fetch_texts = |address: &str| -> Vec<String> {
        let (status, body) = http_request(address, "GET", "/api/page/0", None, None);
        assert_eq!(status, 200, "{body}");
        let page: Value = serde_json::from_str(&body).unwrap();
        page["text"]
            .as_array()
            .unwrap()
            .iter()
            .map(|block| block["text"].as_str().unwrap().to_owned())
            .collect()
    };
    let put_texts = |address: &str, texts: &[String], client: &str| {
        let body = json!(texts).to_string();
        let (status, response) =
            http_request(address, "PUT", "/api/page/0/text", Some(&body), Some(client));
        assert_eq!(status, 200, "{response}");
    };

    // A change before connect is not announced after connecting.
    let mut texts = fetch_texts(&address);
    texts[0].push_str(" preconnect edit");
    put_texts(&address, &texts, "user");
    let summary = mcp.tool("connect", json!({"port": port}));
    assert_eq!(summary["port"], port);
    let meta = mcp.tool("get_meta", json!({}));
    assert!(meta["pages"].is_array());
    assert_eq!(meta["presence"]["agent"]["connected"], true);
    assert_eq!(meta["presence"]["agent"]["status"], "idle");
    assert!(meta["presence"]["agent"]["page"].is_null());

    // A user edit after connect blocks the tool and does not execute it.
    let mut texts = fetch_texts(&address);
    texts[0].push_str(" user edit");
    put_texts(&address, &texts, "user");
    let blocked = mcp.tool_raw("get_page", json!({"page": 0}));
    assert_eq!(blocked["resultType"], "complete");
    assert_eq!(blocked["isError"], Value::Null);
    let notice = blocked["content"][0]["text"].as_str().unwrap();
    assert!(notice.starts_with("Something changed in the s2e session:"), "{notice}");
    assert!(notice.contains("- page index 0: text edited"), "{notice}");
    let meta = mcp.tool("get_meta", json!({}));
    assert!(meta["presence"]["agent"]["page"].is_null(), "blocked get_page changed presence: {meta}");
    assert_eq!(meta["presence"]["agent"]["status"], "idle");
    let page = mcp.tool("get_page", json!({"page": 0}));
    assert_eq!(page["text"][0]["text"], texts[0].as_str());
    let meta = mcp.tool("get_meta", json!({}));
    assert_eq!(meta["presence"]["agent"]["page"], 0);

    // A second external edit blocks a mutation until the agent retries.
    let mut texts = fetch_texts(&address);
    texts[0].push_str(" user edit 2");
    put_texts(&address, &texts, "user");
    let agent_texts = {
        let mut edited = texts.clone();
        edited[0].push_str(" agent edit");
        edited
    };
    let blocked = mcp.tool_raw("update_text", json!({"page": 0, "texts": agent_texts}));
    let notice = blocked["content"][0]["text"].as_str().unwrap();
    assert!(notice.contains("page index 0: text edited"), "{notice}");
    assert_eq!(fetch_texts(&address)[0], texts[0]);
    let updated = mcp.tool("update_text", json!({"page": 0, "texts": agent_texts}));
    assert_eq!(updated["text"][0]["text"], agent_texts[0].as_str());

    // The bridge's own edit does not trigger a notice for the next tool.
    let meta = mcp.tool("get_meta", json!({}));
    assert!(meta["pages"].is_array());
    assert_eq!(meta["presence"]["agent"]["status"], "idle");

    // A failed mutation marks the agent as error until a successful call.
    let failed = mcp.tool_raw("update_text", json!({"page": 0, "texts": []}));
    assert_eq!(failed["isError"], true, "{failed}");
    let (status, body) = http_request(&address, "GET", "/api/meta", None, None);
    assert_eq!(status, 200);
    let live: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(live["presence"]["agent"]["status"], "error");
    let meta = mcp.tool("get_meta", json!({}));
    assert!(meta["pages"].is_array());
    let (status, body) = http_request(&address, "GET", "/api/meta", None, None);
    assert_eq!(status, 200);
    let live: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(live["presence"]["agent"]["status"], "idle");

    // Multiple external changes arrive in one notice, in order.
    let mut texts = fetch_texts(&address);
    texts[0].push_str(" user batch");
    put_texts(&address, &texts, "user");
    let (status, body) =
        http_request(&address, "POST", "/api/review/resolve", Some("{}"), Some("user"));
    assert_eq!(status, 200, "{body}");
    let blocked = mcp.tool_raw("get_meta", json!({}));
    let notice = blocked["content"][0]["text"].as_str().unwrap();
    let text_at = notice.find("page index 0: text edited").unwrap();
    let review_at = notice.find("review queue resolved").unwrap();
    assert!(text_at < review_at, "{notice}");

    // A failed connect leaves the active port and cursor intact.
    let dead_port = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        port
    };
    let failed = mcp.tool_raw("connect", json!({"port": dead_port}));
    assert_eq!(failed["isError"], true, "{failed}");
    let mut texts = fetch_texts(&address);
    texts[0].push_str(" after failed connect");
    put_texts(&address, &texts, "user");
    let blocked = mcp.tool_raw("get_meta", json!({}));
    let notice = blocked["content"][0]["text"].as_str().unwrap();
    assert!(notice.contains("page index 0: text edited"), "{notice}");

    let (status, _rest, _stderr) = mcp.finish();
    assert!(status.success());
    let (status, body) = http_request(&address, "GET", "/api/meta", None, None);
    assert_eq!(status, 200);
    let live: Value = serde_json::from_str(&body).unwrap();
    assert!(live["presence"]["agent"].is_null(), "disconnect did not clear agent: {live}");
    let _ = api.finish();
}

#[test]
fn mcp_reports_dead_session_during_change_check() {
    let (dir, pdf) = fixture_pdf(FixtureKind::VectorDiagram);
    let config = dir.path().join("config");
    let bundle = dir.path().join("book.S2E");
    let save_body = json!({"bundle": bundle}).to_string();
    let output = Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "api",
            "--source",
            pdf.to_str().unwrap(),
            "--method",
            "POST",
            "--path",
            "/api/save",
            "--body",
            &save_body,
        ])
        .env("SCORE2EBOOK_CONFIG_DIR", &config)
        .output()
        .unwrap();
    assert!(output.status.success());
    let api = ApiSession::start(&bundle, &config);
    let port = api.port();
    let mut mcp = McpProcess::start(&config);
    mcp.tool("connect", json!({"port": port}));
    let _ = api.finish();
    let result = mcp.tool_raw("get_meta", json!({}));
    assert_eq!(result["resultType"], "complete");
    assert_eq!(result["isError"], true, "{result}");
    let message = result["content"][0]["text"].as_str().unwrap();
    assert!(message.contains(&port.to_string()), "{message}");
    let (status, rest, stderr) = mcp.finish();
    assert!(status.success(), "{status:?} {stderr}");
    assert!(rest.is_empty(), "stray stdout: {rest:?}");
}

#[test]
fn mcp_connect_switches_and_cleans_presence_on_disconnect() {
    let (dir, pdf) = fixture_pdf(FixtureKind::VectorDiagram);
    let config = dir.path().join("config");
    let bundle = dir.path().join("book.S2E");
    let save_body = json!({"bundle": bundle}).to_string();
    let output = Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "api",
            "--source",
            pdf.to_str().unwrap(),
            "--method",
            "POST",
            "--path",
            "/api/save",
            "--body",
            &save_body,
        ])
        .env("SCORE2EBOOK_CONFIG_DIR", &config)
        .output()
        .unwrap();
    assert!(output.status.success());
    let api_a = ApiSession::start(&bundle, &config);
    let api_b = ApiSession::start(&bundle, &config);
    let (address_a, port_a) = (api_a.address.clone(), api_a.port());
    let (address_b, port_b) = (api_b.address.clone(), api_b.port());
    assert_ne!(port_a, port_b);
    let mut mcp = McpProcess::start(&config);

    let presence = |address: &str| -> Value {
        let (status, body) = http_request(address, "GET", "/api/meta", None, None);
        assert_eq!(status, 200);
        serde_json::from_str::<Value>(&body).unwrap()["presence"]["agent"].clone()
    };

    mcp.tool("connect", json!({"port": port_a}));
    assert_eq!(presence(&address_a)["status"], "idle");
    assert_eq!(presence(&address_b), Value::Null);

    mcp.tool("connect", json!({"port": port_b}));
    assert_eq!(presence(&address_a), Value::Null, "old session kept presence");
    assert_eq!(presence(&address_b)["status"], "idle");

    let (status, rest, stderr) = mcp.finish();
    assert!(status.success(), "{status:?} {stderr}");
    assert!(rest.is_empty(), "stray stdout: {rest:?}");
    assert_eq!(presence(&address_b), Value::Null, "disconnect left presence");
    let _ = api_a.finish();
    let _ = api_b.finish();
}

#[test]
fn mcp_slice_merge_translation_tools_work_on_live_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(FixtureKind::ProseOnly);
    let pdf = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf).unwrap();
    let config = dir.path().join("config");
    let pdf_bytes = std::fs::read(&pdf).unwrap();
    let bundle = dir.path().join("book.S2E");
    let save_body = json!({"bundle": bundle}).to_string();
    let output = Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "api",
            "--source",
            pdf.to_str().unwrap(),
            "--method",
            "POST",
            "--path",
            "/api/save",
            "--body",
            &save_body,
        ])
        .env("SCORE2EBOOK_CONFIG_DIR", &config)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "preparing bundle failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let api = ApiSession::start(&bundle, &config);
    let port = api.port();
    let mut mcp = McpProcess::start(&config);
    let summary = mcp.tool("connect", json!({"port": port}));
    assert_eq!(summary["port"], port);
    let meta = mcp.tool("get_meta", json!({}));
    assert!(meta["series"].is_null());
    assert!(meta["translation"].is_null());

    let out_dir = dir.path().join("slices");
    let split = mcp.tool(
        "split_project",
        json!({"out_dir": out_dir, "pages_per_slice": 2}),
    );
    let series_id = split["series_id"].as_str().unwrap().to_owned();
    let slices = split["slices"].as_array().unwrap();
    assert_eq!(slices.len(), 1, "{split}");
    let first = PathBuf::from(slices[0]["path"].as_str().unwrap());
    assert!(first.is_file());
    assert_eq!(slices[0]["index"], 1);
    assert_eq!(slices[0]["total"], 1);

    let merged = dir.path().join("merged.S2E");
    let merge = mcp.tool(
        "merge_projects",
        json!({
            "inputs": [first.display().to_string()],
            "out": merged.display().to_string()
        }),
    );
    assert_eq!(merge["path"], merged.display().to_string());
    assert_eq!(merge["pages"], 1);
    assert_eq!(merge["series_id"], series_id);
    assert_eq!(merge["warnings"].as_array().unwrap().len(), 0);
    let (merged_pdf, merged_project) = read_bundle(&merged).unwrap();
    assert_eq!(merged_pdf, pdf_bytes);
    assert!(merged_project.series.is_none());
    let indices: Vec<u32> = merged_project
        .doc
        .pages
        .iter()
        .map(|page| page.index)
        .collect();
    assert_eq!(indices, vec![0]);

    let slice_api = ApiSession::start(&first, &config);
    let slice_port = slice_api.port();
    let slice_address = slice_api.address.clone();
    let connected = mcp.tool("connect", json!({"port": slice_port}));
    assert_eq!(connected["port"], slice_port);
    let meta = mcp.tool("get_meta", json!({}));
    assert_eq!(meta["series"]["id"], series_id.as_str());
    assert_eq!(meta["series"]["index"], 1);
    assert_eq!(meta["series"]["total"], 1);
    assert!(meta["translation"].is_null());

    let translation = mcp.tool(
        "update_translation",
        json!({
            "source_language": "es",
            "target_language": "en",
            "source_bundle": "book-slice-01.S2E",
            "status": "in_progress"
        }),
    );
    assert_eq!(translation["translation"]["target_language"], "en");
    assert_eq!(translation["translation"]["status"], "in_progress");
    assert_eq!(translation["settings"]["language"], "en");
    assert_eq!(translation["series"]["language"], "en");
    let meta = mcp.tool("get_meta", json!({}));
    assert_eq!(meta["translation"]["source_language"], "es");
    assert_eq!(meta["series"]["language"], "en");

    let page = mcp.tool("get_page", json!({"page": 0}));
    let block_id = page["text"][0]["id"].as_u64().unwrap();
    let mut texts: Vec<String> = page["text"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| block["text"].as_str().unwrap().to_owned())
        .collect();
    texts[0].push_str(" user edit");
    let body = json!(texts).to_string();
    let (status, response) = http_request(
        &slice_address,
        "PUT",
        "/api/page/0/text",
        Some(&body),
        Some("user"),
    );
    assert_eq!(status, 200, "{response}");

    let blocked = mcp.tool_raw(
        "update_page_translation",
        json!({"page": 0, "status": "translated", "blocks": [block_id]}),
    );
    assert_eq!(blocked["resultType"], "complete");
    assert_eq!(blocked["isError"], Value::Null);
    let notice = blocked["content"][0]["text"].as_str().unwrap();
    assert!(
        notice.starts_with("Something changed in the s2e session:"),
        "{notice}"
    );
    assert!(notice.contains("- page index 0: text edited"), "{notice}");

    let updated = mcp.tool(
        "update_page_translation",
        json!({"page": 0, "status": "translated", "blocks": [block_id]}),
    );
    assert_eq!(updated["translation"]["status"], "translated");
    let block = updated["text"]
        .as_array()
        .unwrap()
        .iter()
        .find(|block| block["id"] == json!(block_id))
        .unwrap();
    assert_eq!(block["translation"]["language"], "en");
    assert_eq!(block["translation"]["added"], false);

    let marker = "<<traducción>> Synthetic caption";
    let edited = mcp.tool(
        "edit_page",
        json!({
            "page": 0,
            "edit": {
                "op": "add_translation",
                "rect": {"x0": 40, "y0": 700, "x1": 300, "y1": 740},
                "kind": "caption",
                "text": marker,
                "language": "en"
            }
        }),
    );
    let new_id = edited["focus"]["id"].as_u64().unwrap();
    let added = edited["text"]
        .as_array()
        .unwrap()
        .iter()
        .find(|block| block["id"] == json!(new_id))
        .expect("added translation block present");
    assert_eq!(added["text"], marker);
    assert_eq!(added["kind"], "caption");
    assert_eq!(added["translation"]["added"], true);
    let flow = edited["flow"].as_array().unwrap();
    assert!(
        flow.iter()
            .any(|reference| reference == &json!({"kind": "text", "block": new_id})),
        "{flow:?}"
    );

    let bad = mcp.tool_raw(
        "update_page_translation",
        json!({"page": 0, "status": "translated", "blocks": [9999]}),
    );
    assert_eq!(bad["isError"], true, "{bad}");
    let message = bad["content"][0]["text"].as_str().unwrap();
    assert!(message.contains("no text block 9999 on this page"), "{message}");

    let bad_split = mcp.tool_raw(
        "split_project",
        json!({"out_dir": dir.path().join("again"), "pages_per_slice": 2}),
    );
    assert_eq!(bad_split["isError"], true, "{bad_split}");
    assert!(bad_split["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("already a slice of series"));

    let (status, rest, stderr) = mcp.finish();
    assert!(status.success(), "{status:?} stderr: {stderr}");
    assert!(rest.is_empty(), "stray stdout after closing stdin: {rest:?}");
    let _ = api.finish();
    let _ = slice_api.finish();
}
