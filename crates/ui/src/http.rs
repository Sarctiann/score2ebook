//! Minimal HTTP/1.1 loop shared by the preview and the editor.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver, Sender};

use anyhow::{anyhow, Result};

use crate::response::Response;
use crate::ws;

pub fn serve(
    listener: TcpListener,
    mut handler: impl FnMut(&str, &str, &[u8]) -> Response,
) -> Result<()> {
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let _ = handle_connection_sync(stream, &mut handler);
    }
    Ok(())
}

enum Event {
    Request(PendingRequest),
    Shutdown,
}

struct PendingRequest {
    method: String,
    path: String,
    body: Vec<u8>,
    client: Option<String>,
    reply: Sender<Response>,
}

/// Sends editor requests to the owner loop from another thread.
#[derive(Clone)]
pub struct Client {
    sender: Sender<Event>,
}

impl Client {
    pub fn request(&self, method: &str, path: &str, body: &[u8]) -> Result<Response> {
        let (reply, receiver) = mpsc::channel();
        self.sender
            .send(Event::Request(PendingRequest {
                method: method.to_owned(),
                path: path.to_owned(),
                body: body.to_vec(),
                client: Some("api".to_owned()),
                reply,
            }))
            .map_err(|_| anyhow!("the editor request loop stopped"))?;
        receiver
            .recv()
            .map_err(|_| anyhow!("the editor did not reply"))
    }
}

#[derive(Clone)]
pub struct ShutdownHandle {
    sender: Sender<Event>,
}

impl ShutdownHandle {
    pub fn shutdown(&self) {
        let _ = self.sender.send(Event::Shutdown);
    }
}

/// A concurrent HTTP server whose requests run sequentially on the owner
/// thread that calls `run`.
pub struct Server {
    events: Receiver<Event>,
    client: Client,
    shutdown: ShutdownHandle,
    broadcaster: ws::Broadcaster,
}

impl Server {
    pub fn start(listener: TcpListener) -> Result<Self> {
        let (sender, events) = mpsc::channel();
        let client = Client {
            sender: sender.clone(),
        };
        let shutdown = ShutdownHandle {
            sender: sender.clone(),
        };
        let broadcaster = ws::Broadcaster::new();
        let connection_broadcaster = broadcaster.clone();
        std::thread::spawn(move || serve_connections(listener, sender, connection_broadcaster));
        Ok(Self {
            events,
            client,
            shutdown,
            broadcaster,
        })
    }

    pub fn client(&self) -> Client {
        self.client.clone()
    }

    pub fn shutdown_handle(&self) -> ShutdownHandle {
        self.shutdown.clone()
    }

    pub fn broadcaster(&self) -> ws::Broadcaster {
        self.broadcaster.clone()
    }

    pub fn run(
        self,
        mut handler: impl FnMut(&str, &str, &[u8], Option<&str>) -> Response,
    ) -> Result<()> {
        let Server {
            events,
            client,
            shutdown,
            ..
        } = self;
        drop(client);
        drop(shutdown);
        for event in events {
            match event {
                Event::Shutdown => return Ok(()),
                Event::Request(request) => {
                    let response = handler(
                        &request.method,
                        &request.path,
                        &request.body,
                        request.client.as_deref(),
                    );
                    let _ = request.reply.send(response);
                }
            }
        }
        Ok(())
    }
}

fn serve_connections(
    listener: TcpListener,
    sender: Sender<Event>,
    broadcaster: ws::Broadcaster,
) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let sender = sender.clone();
        let broadcaster = broadcaster.clone();
        std::thread::spawn(move || {
            let _ = handle_connection(stream, &sender, &broadcaster);
        });
    }
}

fn handle_connection(
    mut stream: TcpStream,
    sender: &Sender<Event>,
    broadcaster: &ws::Broadcaster,
) -> Result<()> {
    let Ok(request) = read_request(&stream) else {
        return Ok(());
    };
    if request.method == "GET" && request.path == "/ws" {
        if let Some(upgrade) = header(&request.headers, "upgrade") {
            if !upgrade.eq_ignore_ascii_case("websocket") {
                let response = Response::text(400, "invalid websocket upgrade");
                let _ = write_response(&mut stream, &response);
                return Ok(());
            }
            let Some(key) = header(&request.headers, "sec-websocket-key") else {
                let response = Response::text(400, "missing websocket key");
                let _ = write_response(&mut stream, &response);
                return Ok(());
            };
            return ws::handle_upgrade(stream, key, broadcaster.clone());
        }
    }
    let client = header(&request.headers, "x-s2e-client").map(str::to_owned);
    let (reply, receiver) = mpsc::channel();
    if sender
        .send(Event::Request(PendingRequest {
            method: request.method,
            path: request.path,
            body: request.body,
            client,
            reply,
        }))
        .is_err()
    {
        return Ok(());
    }
    let Ok(response) = receiver.recv() else {
        return Ok(());
    };
    write_response(&mut stream, &response)
}

fn handle_connection_sync(
    stream: TcpStream,
    handler: &mut impl FnMut(&str, &str, &[u8]) -> Response,
) -> Result<()> {
    let mut stream = stream;
    let Ok(request) = read_request(&stream) else {
        return Ok(());
    };
    let response = handler(&request.method, &request.path, &request.body);
    write_response(&mut stream, &response)
}

struct IncomingRequest {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn read_request(stream: &TcpStream) -> Result<IncomingRequest> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Err(anyhow!("empty request"));
    }

    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_owned();
    let path = parts.next().unwrap_or("/").to_owned();

    let mut headers = Vec::new();
    let mut content_length = 0usize;
    loop {
        let mut header = String::new();
        let read = reader.read_line(&mut header)?;
        if read == 0 || header == "\r\n" || header == "\n" {
            break;
        }
        let Some((name, value)) = header.split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let value = value.trim().to_owned();
        if name == "content-length" {
            content_length = value.parse().unwrap_or(0);
        }
        headers.push((name, value));
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body)?;
    }
    Ok(IncomingRequest {
        method,
        path,
        headers,
        body,
    })
}

fn write_response(stream: &mut TcpStream, response: &Response) -> Result<()> {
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
