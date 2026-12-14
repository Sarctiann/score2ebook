//! Start screen served by the local server. The browser and the desktop shell
//! use the same page and upload the source PDF or `.S2E` bundle to the server.

use std::io::Write;
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::json;

use crate::http;
use crate::response::Response;
use crate::session::{Session, SessionRequest, SettingsOverrides};

pub struct Launcher {
    /// Whether the page is shown inside the Tauri window, which needs the
    /// shell marker for the transparent native bar.
    shell: bool,
}

impl Launcher {
    pub fn new(shell: bool) -> Self {
        Self { shell }
    }

    pub fn serve(self, addr: SocketAddr) -> Result<()> {
        let listener = TcpListener::bind(addr)?;
        println!("edit: http://{}/start", listener.local_addr()?);
        std::io::stdout().flush()?;
        self.serve_listener(listener)
    }

    pub fn serve_listener(self, listener: TcpListener) -> Result<()> {
        let port = listener.local_addr()?.port();
        let shell = self.shell;
        let url = if shell {
            format!("http://127.0.0.1:{port}/start?shell=tauri")
        } else {
            format!("http://127.0.0.1:{port}/start")
        };
        let kind = if shell {
            score2ebook_core::sessions::SessionKind::Desktop
        } else {
            score2ebook_core::sessions::SessionKind::Launcher
        };
        let registration = score2ebook_core::sessions::register(
            score2ebook_core::sessions::SessionEntry {
                pid: std::process::id(),
                port,
                url,
                kind,
                source: None,
                started_at: score2ebook_core::sessions::now_ms(),
            },
        );
        let _registration = match registration {
            Ok(guard) => Some(guard),
            Err(error) => {
                eprintln!("s2e: could not register the session: {error:#}");
                None
            }
        };
        let mut launcher = self;
        http::serve(listener, |method, path, body| {
            launcher.respond(method, path, body)
        })
    }

    pub fn respond(&mut self, method: &str, request_path: &str, body: &[u8]) -> Response {
        let path = request_path.split('?').next().unwrap_or(request_path);
        match (method, path) {
            ("GET", "/") | ("GET", "/start") => Response::ok(
                "text/html; charset=utf-8",
                include_str!("../assets/start.html").as_bytes().to_vec(),
            ),
            ("GET", "/assets/start.css") => Response::ok(
                "text/css; charset=utf-8",
                include_str!("../assets/start.css").as_bytes().to_vec(),
            ),
            ("GET", "/assets/start.js") => Response::ok(
                "text/javascript; charset=utf-8",
                include_str!("../assets/start.js").as_bytes().to_vec(),
            ),
            ("GET", "/assets/favicon.png") => Response::ok(
                "image/png",
                include_bytes!("../assets/favicon.png").to_vec(),
            ),
            ("GET", "/api/recent") => self.recent_list(),
            ("POST", "/api/recent/remove") => self.recent_remove(request_path),
            ("POST", "/api/open") => self.open(request_path, body),
            ("POST", "/api/open-path") => self.open_path(request_path),
            _ => Response::text(404, "not found"),
        }
    }

    fn open_path(&self, request_path: &str) -> Response {
        let Some(path) = query_param(request_path, "path") else {
            return Response::text(400, "the request has no path");
        };
        let Some(source) = safe_source(&path) else {
            return Response::text(400, "choose a PDF or a .S2E bundle");
        };
        let pages = query_param(request_path, "pages").filter(|pages| !pages.is_empty());
        // Remember before opening: the session reads the saved page from this
        // entry, and `remember` keeps it.
        let mut state = score2ebook_core::recent::load();
        state.remember(&source);
        if let Some(parent) = source.parent() {
            state.remember_dir(parent);
        }
        let _ = state.save();
        self.start(
            SessionRequest {
                source,
                pages,
                project: None,
                output: None,
                overrides: SettingsOverrides::default(),
            },
            None,
            true,
        )
    }

    fn recent_list(&self) -> Response {
        let state = score2ebook_core::recent::load();
        let entries: Vec<serde_json::Value> = state
            .recent
            .iter()
            .map(|entry| {
                let path = std::path::Path::new(&entry.path);
                serde_json::json!({
                    "path": entry.path,
                    "name": path.file_name().and_then(|name| name.to_str()).unwrap_or(&entry.path),
                    "dir": path.parent().map(|parent| parent.display().to_string()).unwrap_or_default(),
                    "opened_at": entry.opened_at,
                    "exists": path.is_file(),
                })
            })
            .collect();
        Response::json(serde_json::Value::Array(entries))
    }

    fn recent_remove(&self, request_path: &str) -> Response {
        let Some(path) = query_param(request_path, "path") else {
            return Response::text(400, "the request has no path");
        };
        let mut state = score2ebook_core::recent::load();
        state.forget(&path);
        if let Err(error) = state.save() {
            return Response::text(500, format!("saving the recent list: {error:#}"));
        }
        self.recent_list()
    }

    fn open(&self, request_path: &str, body: &[u8]) -> Response {
        let Some(name) = query_param(request_path, "name") else {
            return Response::text(400, "the upload has no file name");
        };
        let Some(name) = safe_name(&name) else {
            return Response::text(400, "upload a PDF or a .S2E bundle");
        };
        if body.is_empty() {
            return Response::text(400, "the uploaded file is empty");
        }
        let pages = query_param(request_path, "pages").filter(|pages| !pages.is_empty());

        let temp = match tempfile::TempDir::new() {
            Ok(temp) => temp,
            Err(error) => {
                return Response::text(500, format!("creating a work directory: {error}"))
            }
        };
        let source = temp.path().join(&name);
        if let Err(error) = std::fs::write(&source, body) {
            return Response::text(500, format!("writing {}: {error}", source.display()));
        }

        self.start(
            SessionRequest {
                source,
                pages,
                project: None,
                output: None,
                overrides: SettingsOverrides::default(),
            },
            Some(temp),
            false,
        )
    }

    fn start(&self, request: SessionRequest, work: Option<tempfile::TempDir>, track: bool) -> Response {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // Keep the uploaded file and its working copy alive for the session.
            let _work = work;
            if track {
                let mut state = score2ebook_core::recent::load();
                state.remember(&request.source);
                if let Some(parent) = request.source.parent() {
                    state.remember_dir(parent);
                }
                let _ = state.save();
            }
            let session =
                match Session::open_with_recent(request, score2ebook_core::recent::state_path()) {
                    Ok(session) => session,
                    Err(error) => {
                        let _ = sender.send(Err(format!("{error:#}")));
                        return;
                    }
                };
            let listener = match TcpListener::bind(("127.0.0.1", 0)) {
                Ok(listener) => listener,
                Err(error) => {
                    let _ = sender.send(Err(format!("binding the editor: {error}")));
                    return;
                }
            };
            let port = match listener.local_addr() {
                Ok(addr) => addr.port(),
                Err(error) => {
                    let _ = sender.send(Err(format!("reading the editor port: {error}")));
                    return;
                }
            };
            let _ = sender.send(Ok(port));
            if let Err(error) = session.serve_listener(listener) {
                eprintln!("s2e: {error:#}");
            }
        });

        let port = match receiver.recv() {
            Ok(Ok(port)) => port,
            Ok(Err(error)) => return Response::text(400, error),
            Err(_) => return Response::text(500, "the editor thread stopped before it was ready"),
        };
        let shell = if self.shell { "?shell=tauri" } else { "" };
        Response::json(json!({
            "url": format!("http://127.0.0.1:{port}/edit{shell}"),
        }))
    }
}

fn safe_source(path: &str) -> Option<PathBuf> {
    let path = std::fs::canonicalize(path).ok()?;
    if !path.is_file() {
        return None;
    }
    let extension = path.extension()?.to_str()?;
    if !extension.eq_ignore_ascii_case("pdf") && !extension.eq_ignore_ascii_case("s2e") {
        return None;
    }
    Some(path)
}

fn safe_name(name: &str) -> Option<String> {
    let name = Path::new(name).file_name()?.to_str()?;
    if name.is_empty() {
        return None;
    }
    let extension = Path::new(name).extension()?.to_str()?;
    if !extension.eq_ignore_ascii_case("pdf") && !extension.eq_ignore_ascii_case("s2e") {
        return None;
    }
    Some(name.to_owned())
}

fn query_param(request_path: &str, key: &str) -> Option<String> {
    let query = request_path.split_once('?')?.1;
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name == key {
            return Some(percent_decode(value));
        }
    }
    None
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = &value[index + 1..index + 3];
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        decoded.push(byte);
                        index += 3;
                    }
                    Err(_) => {
                        decoded.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}
