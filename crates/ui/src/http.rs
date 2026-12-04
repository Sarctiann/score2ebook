//! Minimal HTTP/1.1 loop shared by the preview and the editor.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};

use anyhow::Result;

pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub filename: Option<String>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn ok(content_type: &'static str, body: Vec<u8>) -> Self {
        Self {
            status: 200,
            content_type,
            filename: None,
            body,
        }
    }

    pub fn text(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            content_type: "text/plain; charset=utf-8",
            filename: None,
            body: body.into().into_bytes(),
        }
    }

    pub fn json(value: serde_json::Value) -> Self {
        Self::ok("application/json", value.to_string().into_bytes())
    }

    /// A file the browser saves instead of rendering.
    pub fn attachment(
        content_type: &'static str,
        filename: impl Into<String>,
        body: Vec<u8>,
    ) -> Self {
        Self {
            status: 200,
            content_type,
            filename: Some(filename.into().replace('"', "_")),
            body,
        }
    }
}

pub fn serve(
    listener: TcpListener,
    mut handler: impl FnMut(&str, &str, &[u8]) -> Response,
) -> Result<()> {
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let _ = handle_connection(stream, &mut handler);
    }
    Ok(())
}

fn handle_connection(
    mut stream: TcpStream,
    handler: &mut impl FnMut(&str, &str, &[u8]) -> Response,
) -> Result<()> {
    let (method, path, body) = {
        let mut reader = BufReader::new(&stream);
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }

        let mut parts = line.split_whitespace();
        let method = parts.next().unwrap_or("GET").to_owned();
        let path = parts.next().unwrap_or("/").to_owned();

        let mut content_length = 0usize;
        loop {
            let mut header = String::new();
            let read = reader.read_line(&mut header)?;
            if read == 0 || header == "\r\n" || header == "\n" {
                break;
            }
            if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                content_length = value.trim().parse().unwrap_or(0);
            }
        }

        let mut body = vec![0u8; content_length];
        if content_length > 0 {
            reader.read_exact(&mut body)?;
        }
        (method, path, body)
    };

    let response = handler(&method, &path, &body);
    let disposition = response
        .filename
        .as_ref()
        .map(|filename| format!("Content-Disposition: attachment; filename=\"{filename}\"\r\n"))
        .unwrap_or_default();
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n{disposition}Cache-Control: no-store\r\nConnection: close\r\n\r\n",
        response.status,
        reason(response.status),
        response.content_type,
        response.body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(&response.body)?;
    stream.flush()?;
    Ok(())
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        500 => "Internal Server Error",
        _ => "OK",
    }
}
