//! Localhost HTTP bridge from the MCP stdio process to a live s2e session.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::{json, Value};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
const IO_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Default)]
pub(crate) struct Bridge {
    port: Option<u16>,
}

impl Bridge {
    pub fn connect(&mut self, port: u16) -> Result<Value, String> {
        if port == 0 {
            return Err("port must be between 1 and 65535".to_owned());
        }
        let meta = http_json(port, "GET", "/api/meta", None)?;
        if meta.get("editor").and_then(Value::as_bool) != Some(true) {
            return Err(format!(
                "port {port} is not an editable s2e session (missing editor: true in /api/meta)"
            ));
        }
        self.port = Some(port);
        Ok(summary(port, &meta))
    }

    pub fn presence(&self, page: u32) -> Result<Value, String> {
        self.request(
            "PUT",
            "/api/presence",
            Some(&json!({ "client": "agent", "page": page })),
        )
    }

    pub fn request(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value, String> {
        let port = self.port.ok_or_else(|| {
            "No live session connected. Call sessions_list, then connect with the port shown in the s2e inspector (or use /s2e:connect <port>).".to_owned()
        })?;
        http_json(port, method, path, body)
    }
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

fn http_json(port: u16, method: &str, path: &str, body: Option<&Value>) -> Result<Value, String> {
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
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\nContent-Length: {}\r\n",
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
