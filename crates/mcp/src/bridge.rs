//! Localhost HTTP bridge from the MCP stdio process to a live s2e session.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::{json, Value};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
const IO_TIMEOUT: Duration = Duration::from_secs(120);

pub(crate) struct Bridge {
    port: Option<u16>,
    client_id: String,
    cursor: Option<u64>,
    status: Option<String>,
}

impl Default for Bridge {
    fn default() -> Self {
        Self {
            port: None,
            client_id: format!("mcp-{}", std::process::id()),
            cursor: None,
            status: None,
        }
    }
}

impl Bridge {
    pub fn connect(&mut self, port: u16) -> Result<Value, String> {
        if port == 0 {
            return Err("port must be between 1 and 65535".to_owned());
        }
        let meta = http_json(port, &self.client_id, "GET", "/api/meta", None)?;
        if meta.get("editor").and_then(Value::as_bool) != Some(true) {
            return Err(format!(
                "port {port} is not an editable s2e session (missing editor: true in /api/meta)"
            ));
        }
        let changes = http_json(port, &self.client_id, "GET", "/api/changes", None)?;
        let latest = changes
            .get("latest")
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("invalid /api/changes response from port {port}: missing latest"))?;
        presence_status_on(port, &self.client_id, "idle")?;
        let previous = self.port.filter(|old| *old != port);
        self.port = Some(port);
        self.cursor = Some(latest);
        self.status = Some("idle".to_owned());
        if let Some(old) = previous {
            let _ = http_json(
                old,
                &self.client_id,
                "PUT",
                "/api/presence",
                Some(&json!({ "client": "agent", "connected": false })),
            );
        }
        Ok(summary(port, &meta))
    }

    pub fn set_status(&mut self, status: &str) -> Result<Value, String> {
        let port = self.port.ok_or_else(no_session_error)?;
        if self.status.as_deref() == Some(status) {
            return Ok(Value::Null);
        }
        let value = presence_status_on(port, &self.client_id, status)?;
        self.status = Some(status.to_owned());
        Ok(value)
    }

    pub fn disconnect(&mut self) {
        if let Some(port) = self.port {
            let _ = http_json(
                port,
                &self.client_id,
                "PUT",
                "/api/presence",
                Some(&json!({ "client": "agent", "connected": false })),
            );
        }
        self.port = None;
        self.cursor = None;
        self.status = None;
    }

    pub fn take_change_notice(&mut self) -> Result<Option<String>, String> {
        let Some(port) = self.port else {
            return Ok(None);
        };
        let since = self.cursor.unwrap_or(0);
        let response = http_json(
            port,
            &self.client_id,
            "GET",
            &format!("/api/changes?since={since}"),
            None,
        )?;
        let latest = response
            .get("latest")
            .and_then(Value::as_u64)
            .unwrap_or(since);
        self.cursor = Some(latest);
        Ok(format_change_notice(&response))
    }

    pub fn presence(&mut self, page: u32) -> Result<Value, String> {
        self.request(
            "PUT",
            "/api/presence",
            Some(&json!({ "client": "agent", "page": page })),
        )
    }

    pub fn request(
        &mut self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, String> {
        let port = self.port.ok_or_else(no_session_error)?;
        let mutation = method != "GET" && path != "/api/presence";
        if mutation {
            self.set_status("working")?;
        }
        let result = http_json(port, &self.client_id, method, path, body);
        match &result {
            Ok(_) => {
                let _ = self.set_status("idle");
            }
            Err(_) => {
                let _ = self.set_status("error");
            }
        }
        result
    }
}

pub(crate) fn format_change_notice(response: &Value) -> Option<String> {
    let changes = response.get("changes").and_then(Value::as_array)?;
    if changes.is_empty() {
        return None;
    }
    let mut lines = vec!["Something changed in the s2e session:".to_owned()];
    for entry in changes {
        if let Some(summary) = entry.get("summary").and_then(Value::as_str) {
            lines.push(format!("- {summary}"));
        }
    }
    if response.get("truncated").and_then(Value::as_bool) == Some(true) {
        lines.push("Older changes were dropped from the journal.".to_owned());
    }
    lines.push("Re-read the affected state before retrying your tool call.".to_owned());
    Some(lines.join("\n"))
}

fn no_session_error() -> String {
    "No live session connected. Call sessions_list, then connect with the port shown in the s2e inspector (or use /s2e:connect <port>).".to_owned()
}

fn presence_status_on(port: u16, client: &str, status: &str) -> Result<Value, String> {
    http_json(
        port,
        client,
        "PUT",
        "/api/presence",
        Some(&json!({ "client": "agent", "status": status })),
    )
}

fn summary(port: u16, meta: &Value) -> Value {
    let pages = meta
        .get("pages")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    json!({
        "port": port,
        "url": format!("http://127.0.0.1:{port}/edit"),
        "source": meta.get("source").cloned().unwrap_or(Value::Null),
        "project": meta.get("project").cloned().unwrap_or(Value::Null),
        "bundle": meta.get("bundle").cloned().unwrap_or(Value::Null),
        "output": meta.get("output").cloned().unwrap_or(Value::Null),
        "pages": pages,
        "unresolved": meta.get("unresolved").cloned().unwrap_or(Value::Null),
        "progress": meta.get("progress").cloned().unwrap_or(Value::Null),
    })
}

fn http_json(
    port: u16,
    client: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<Value, String> {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT)
        .map_err(|error| format!("cannot connect to 127.0.0.1:{port}: {error}"))?;
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));

    let payload = match body {
        Some(value) => value.to_string().into_bytes(),
        None => Vec::new(),
    };
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nX-S2E-Client: {client}\r\nConnection: close\r\nContent-Length: {}\r\n",
        payload.len()
    );
    if body.is_some() {
        request.push_str("Content-Type: application/json\r\n");
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .and_then(|()| stream.write_all(&payload))
        .and_then(|()| stream.flush())
        .map_err(|error| format!("sending {method} {path} to 127.0.0.1:{port}: {error}"))?;

    let mut reader = BufReader::new(&mut stream);
    let mut status_line = String::new();
    if reader
        .read_line(&mut status_line)
        .map_err(|error| format!("reading the response to {method} {path}: {error}"))?
        == 0
    {
        return Err(format!(
            "live session on 127.0.0.1:{port} closed the connection without a response"
        ));
    }
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| format!("invalid HTTP status line for {method} {path}: {status_line:?}"))?;

    let mut content_length: Option<usize> = None;
    loop {
        let mut line = String::new();
        let read = reader
            .read_line(&mut line)
            .map_err(|error| format!("reading response headers for {method} {path}: {error}"))?;
        if read == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse().ok();
            }
        }
    }

    let mut response_body = Vec::new();
    match content_length {
        Some(length) => {
            response_body.resize(length, 0);
            reader
                .read_exact(&mut response_body)
                .map_err(|error| format!("reading the body for {method} {path}: {error}"))?;
        }
        None => {
            reader
                .read_to_end(&mut response_body)
                .map_err(|error| format!("reading the body for {method} {path}: {error}"))?;
        }
    }

    if !(200..300).contains(&status) {
        let text = String::from_utf8_lossy(&response_body);
        let snippet = text.trim();
        let snippet: String = snippet.chars().take(400).collect();
        return Err(format!(
            "live session returned HTTP {status} for {method} {path}: {snippet}"
        ));
    }
    serde_json::from_slice(&response_body)
        .map_err(|error| format!("invalid JSON response for {method} {path}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn format_change_notice_returns_none_without_changes() {
        assert_eq!(
            format_change_notice(&json!({"latest": 3, "truncated": false, "changes": []})),
            None
        );
    }

    #[test]
    fn format_change_notice_lists_summaries_in_order() {
        let notice = format_change_notice(&json!({
            "latest": 2,
            "truncated": false,
            "changes": [
                {"seq": 1, "summary": "page index 0: text edited"},
                {"seq": 2, "summary": "project saved"}
            ]
        }))
        .unwrap();
        assert_eq!(
            notice,
            "Something changed in the s2e session:\n- page index 0: text edited\n- project saved\nRe-read the affected state before retrying your tool call."
        );
    }

    #[test]
    fn format_change_notice_mentions_truncation() {
        let notice = format_change_notice(&json!({
            "latest": 300,
            "truncated": true,
            "changes": [{"seq": 300, "summary": "output exported"}]
        }))
        .unwrap();
        assert_eq!(
            notice,
            "Something changed in the s2e session:\n- output exported\nOlder changes were dropped from the journal.\nRe-read the affected state before retrying your tool call."
        );
    }
    use std::io::{BufReader as StdBufReader, Read, Write};
    use std::net::TcpListener;
    use std::thread::JoinHandle;

    fn fake_http_server(responses: Vec<(u16, &'static str)>) -> (u16, JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for (status, body) in responses {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = StdBufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let mut content_length = 0usize;
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap() == 0
                        || header == "\r\n"
                        || header == "\n"
                    {
                        break;
                    }
                    if let Some(value) = header
                        .to_ascii_lowercase()
                        .strip_prefix("content-length:")
                    {
                        content_length = value.trim().parse().unwrap_or(0);
                    }
                }
                let mut payload = vec![0u8; content_length];
                if content_length > 0 {
                    reader.read_exact(&mut payload).unwrap();
                }
                requests.push(format!("{}{}", line.trim(), String::from_utf8_lossy(&payload)));
                let response = format!(
                    "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).unwrap();
                stream.flush().unwrap();
            }
            requests
        });
        (port, handle)
    }

    #[test]
    fn failed_connect_does_not_leave_agent_presence() {
        let (port, handle) = fake_http_server(vec![
            (200, r#"{"editor":true,"pages":[]}"#),
            (500, "no changes route"),
        ]);
        let mut bridge = Bridge::default();
        let error = bridge.connect(port).unwrap_err();
        assert!(error.contains("HTTP 500"), "{error}");
        let requests = handle.join().unwrap();
        assert_eq!(requests.len(), 2, "{requests:?}");
        assert!(requests[0].starts_with("GET /api/meta "), "{requests:?}");
        assert!(requests[1].starts_with("GET /api/changes "), "{requests:?}");
        assert!(
            !requests.iter().any(|request| request.contains("/api/presence")),
            "{requests:?}"
        );
    }

    #[test]
    fn mutation_requests_show_working_then_idle_or_error() {
        let (port, handle) = fake_http_server(vec![
            (200, r#"{"presence":{}}"#),
            (200, r#"{"page":0}"#),
            (200, r#"{"presence":{}}"#),
        ]);
        let mut bridge = Bridge {
            port: Some(port),
            client_id: "mcp-test".to_owned(),
            cursor: Some(0),
            status: Some("idle".to_owned()),
        };
        let value = bridge
            .request("PUT", "/api/page/0/text", Some(&json!(["edited"])))
            .unwrap();
        assert_eq!(value["page"], 0);
        let requests = handle.join().unwrap();
        assert_eq!(requests.len(), 3, "{requests:?}");
        assert!(requests[0].starts_with("PUT /api/presence "), "{requests:?}");
        assert!(requests[0].contains("\"status\":\"working\""), "{requests:?}");
        assert!(requests[1].starts_with("PUT /api/page/0/text "), "{requests:?}");
        assert!(requests[2].starts_with("PUT /api/presence "), "{requests:?}");
        assert!(requests[2].contains("\"status\":\"idle\""), "{requests:?}");

        let (port, handle) = fake_http_server(vec![
            (200, r#"{"presence":{}}"#),
            (500, "rejected"),
            (200, r#"{"presence":{}}"#),
        ]);
        let mut bridge = Bridge {
            port: Some(port),
            client_id: "mcp-test".to_owned(),
            cursor: Some(0),
            status: Some("idle".to_owned()),
        };
        let error = bridge
            .request("PUT", "/api/page/0/text", Some(&json!(["edited"])))
            .unwrap_err();
        assert!(error.contains("HTTP 500"), "{error}");
        let requests = handle.join().unwrap();
        assert!(requests[0].contains("\"status\":\"working\""), "{requests:?}");
        assert!(requests[2].contains("\"status\":\"error\""), "{requests:?}");
    }

}
