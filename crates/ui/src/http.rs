//! Minimal HTTP/1.1 loop shared by the preview and the editor.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{self, Receiver, Sender};

use anyhow::{anyhow, Result};

use crate::response::Response;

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
        std::thread::spawn(move || serve_connections(listener, sender));
        Ok(Self {
            events,
            client,
            shutdown,
        })
    }

    pub fn client(&self) -> Client {
        self.client.clone()
    }

    pub fn shutdown_handle(&self) -> ShutdownHandle {
        self.shutdown.clone()
    }

    pub fn run(self, mut handler: impl FnMut(&str, &str, &[u8]) -> Response) -> Result<()> {
        let Server {
            events,
            client,
            shutdown,
        } = self;
        drop(client);
        drop(shutdown);
        for event in events {
            match event {
                Event::Shutdown => return Ok(()),
                Event::Request(request) => {
                    let response = handler(&request.method, &request.path, &request.body);
                    let _ = request.reply.send(response);
                }
            }
        }
        Ok(())
    }
}

fn serve_connections(listener: TcpListener, sender: Sender<Event>) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let sender = sender.clone();
        std::thread::spawn(move || {
            let _ = handle_connection(stream, &sender);
        });
    }
}

fn handle_connection(mut stream: TcpStream, sender: &Sender<Event>) -> Result<()> {
    let Ok((method, path, body)) = read_request(&stream) else {
        return Ok(());
    };
    let (reply, receiver) = mpsc::channel();
    if sender
        .send(Event::Request(PendingRequest {
            method,
            path,
            body,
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
    let Ok((method, path, body)) = read_request(&stream) else {
        return Ok(());
    };
    let response = handler(&method, &path, &body);
    write_response(&mut stream, &response)
}

fn read_request(stream: &TcpStream) -> Result<(String, String, Vec<u8>)> {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Err(anyhow!("empty request"));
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
    Ok((method, path, body))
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
