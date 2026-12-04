//! Start screen: file pickers, source suggestions and opening a session.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};

use anyhow::{Context, Result};
use score2ebook_ui::session::{Session, SessionRequest, SettingsOverrides, Suggestions};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

#[derive(serde::Serialize)]
pub struct StartState {
    pub source: Option<String>,
}

#[derive(serde::Deserialize)]
pub struct StartRequest {
    pub source: String,
    pub pages: Option<String>,
    pub project: Option<String>,
    pub output: String,
}

#[tauri::command]
pub fn initial_state() -> StartState {
    StartState {
        source: std::env::args().nth(1),
    }
}

#[tauri::command]
pub fn describe_source(source: String) -> Result<Suggestions, String> {
    Suggestions::for_source(Path::new(&source)).map_err(|error| format!("{error:#}"))
}

#[tauri::command]
pub fn pick_source() -> Option<String> {
    rfd::FileDialog::new()
        .add_filter("PDF or .S2E", &["pdf", "s2e", "PDF", "S2E"])
        .pick_file()
        .map(|path| path.display().to_string())
}

#[tauri::command]
pub fn pick_project(default: Option<String>) -> Option<String> {
    let dialog = dialog_at(
        rfd::FileDialog::new().add_filter("Project", &["json"]),
        default,
    );
    dialog.save_file().map(|path| path.display().to_string())
}

#[tauri::command]
pub fn pick_output(default: Option<String>) -> Option<String> {
    let dialog = dialog_at(
        rfd::FileDialog::new()
            .add_filter("EPUB", &["epub"])
            .add_filter("CBZ", &["cbz"]),
        default,
    );
    dialog
        .save_file()
        .map(with_epub_default)
        .map(|path| path.display().to_string())
}

#[tauri::command]
pub async fn open_session(app: AppHandle, request: StartRequest) -> Result<(), String> {
    let request = SessionRequest {
        source: PathBuf::from(request.source),
        pages: request.pages,
        project: request.project.map(PathBuf::from),
        output: PathBuf::from(request.output),
        overrides: SettingsOverrides::default(),
    };
    let receiver = spawn_session(request);
    let received = tauri::async_runtime::spawn_blocking(move || receiver.recv())
        .await
        .map_err(|error| error.to_string())?;
    let port = received
        .map_err(|error| error.to_string())?
        .map_err(|error| format!("{error:#}"))?;

    editor_window(&app, port).map_err(|error| format!("{error:#}"))?;
    if let Some(start) = app.get_webview_window("start") {
        let _ = start.close();
    }
    Ok(())
}

pub fn spawn_session(request: SessionRequest) -> Receiver<Result<u16>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let session = match Session::open(request) {
            Ok(session) => session,
            Err(error) => {
                let _ = sender.send(Err(error));
                return;
            }
        };
        let listener = match TcpListener::bind(("127.0.0.1", 0)) {
            Ok(listener) => listener,
            Err(error) => {
                let _ = sender.send(Err(error.into()));
                return;
            }
        };
        let port = match listener.local_addr() {
            Ok(addr) => addr.port(),
            Err(error) => {
                let _ = sender.send(Err(error.into()));
                return;
            }
        };
        let _ = sender.send(Ok(port));
        if let Err(error) = session.serve_listener(listener) {
            eprintln!("s2e: {error:#}");
        }
    });
    receiver
}

pub fn editor_window(app: &AppHandle, port: u16) -> Result<()> {
    let url: url::Url = format!("http://127.0.0.1:{port}/edit?shell=tauri")
        .parse()
        .context("invalid editor URL")?;
    let mut window = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
        .title("s2eUI")
        .inner_size(1400.0, 900.0);
    #[cfg(target_os = "macos")]
    {
        window = window
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true);
    }
    let window = window.build()?;
    window.show()?;
    Ok(())
}

pub fn start_window(app: &AppHandle) -> Result<()> {
    let mut window = WebviewWindowBuilder::new(app, "start", WebviewUrl::App("index.html".into()))
        .title("s2eUI")
        .inner_size(760.0, 560.0)
        .center();
    #[cfg(target_os = "macos")]
    {
        window = window
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true);
    }
    let window = window.build()?;
    window.show()?;
    Ok(())
}

pub fn direct_request(source: PathBuf, output: PathBuf) -> SessionRequest {
    SessionRequest {
        source,
        pages: None,
        project: None,
        output: with_epub_default(output),
        overrides: SettingsOverrides::default(),
    }
}

fn dialog_at(mut dialog: rfd::FileDialog, default: Option<String>) -> rfd::FileDialog {
    if let Some(default) = default {
        let path = PathBuf::from(default);
        if let Some(parent) = path.parent() {
            dialog = dialog.set_directory(parent);
        }
        if let Some(name) = path.file_name() {
            dialog = dialog.set_file_name(name.to_string_lossy());
        }
    }
    dialog
}

fn with_epub_default(path: PathBuf) -> PathBuf {
    if path.extension().is_some() {
        path
    } else {
        path.with_extension("epub")
    }
}
