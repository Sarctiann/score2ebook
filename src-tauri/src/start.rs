//! Window launch, native path pickers for the editor and the direct session.

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use anyhow::{Context, Result, anyhow};
use score2ebook_ui::session::{Session, SessionRequest, SettingsOverrides};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

#[tauri::command]
pub fn pick_source() -> Option<String> {
    let state = score2ebook_core::recent::load();
    let fallback = projects_dir()
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_default();
    let picked = with_start_dir(
        rfd::FileDialog::new().add_filter("PDF or .S2E", &["pdf", "s2e", "PDF", "S2E"]),
        Some(state.dialog_dir(fallback)),
    )
    .pick_file();
    if let Some(path) = &picked {
        let mut state = score2ebook_core::recent::load();
        if let Some(parent) = path.parent() {
            state.remember_dir(parent);
            let _ = state.save();
        }
    }
    picked.map(|path| path.display().to_string())
}

#[tauri::command]
pub fn pick_bundle(default: Option<String>) -> Option<String> {
    let dialog = with_start_dir(
        dialog_at(
            rfd::FileDialog::new().add_filter("Score2ebook bundle", &["s2e", "S2E"]),
            default,
        ),
        projects_dir(),
    );
    dialog
        .save_file()
        .map(with_s2e_default)
        .map(|path| path.display().to_string())
}

#[tauri::command]
pub fn pick_output(default: Option<String>) -> Option<String> {
    let dialog = with_start_dir(
        dialog_at(
            rfd::FileDialog::new()
                .add_filter("EPUB", &["epub"])
                .add_filter("CBZ", &["cbz"]),
            default,
        ),
        outputs_dir(),
    );
    dialog
        .save_file()
        .map(with_epub_default)
        .map(|path| path.display().to_string())
}

pub fn spawn_session(request: SessionRequest) -> Receiver<Result<u16>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let source = request.source.clone();
        let session =
            match Session::open_with_recent(request, score2ebook_core::recent::state_path()) {
                Ok(session) => session,
                Err(error) => {
                    let _ = sender.send(Err(error));
                    return;
                }
            };
        let mut recent = score2ebook_core::recent::load();
        recent.remember(&source);
        if let Some(parent) = source.parent() {
            recent.remember_dir(parent);
        }
        let _ = recent.save();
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
        if let Err(error) = session.serve_listener_as(
            listener,
            score2ebook_core::sessions::SessionKind::Desktop,
        ) {
            eprintln!("s2e: {error:#}");
        }
    });
    receiver
}

pub fn open_blocking(app: &AppHandle, source: PathBuf, output: Option<PathBuf>) -> Result<()> {
    let request = SessionRequest {
        source,
        pages: None,
        project: None,
        output: output.map(with_epub_default),
        overrides: SettingsOverrides::default(),
    };
    let receiver = spawn_session(request);
    let port = receiver
        .recv()
        .map_err(|_| anyhow!("the editor thread stopped before it was ready"))??;
    show_editor(app, port)
}

pub fn open_async(app: AppHandle, source: PathBuf) {
    std::thread::spawn(move || {
        let request = SessionRequest {
            source,
            pages: None,
            project: None,
            output: None,
            overrides: SettingsOverrides::default(),
        };
        let receiver = spawn_session(request);
        match receiver.recv() {
            Ok(Ok(port)) => {
                let handle = app.clone();
                let _ = app.run_on_main_thread(move || {
                    if let Err(error) = show_editor(&handle, port) {
                        eprintln!("s2e: {error:#}");
                    }
                });
            }
            Ok(Err(error)) => eprintln!("s2e: {error:#}"),
            Err(_) => eprintln!("s2e: the editor thread stopped before it was ready"),
        }
    });
}

pub fn show_editor(app: &AppHandle, port: u16) -> Result<()> {
    let url: url::Url = format!("http://127.0.0.1:{port}/edit?shell=tauri")
        .parse()
        .context("invalid editor URL")?;
    if let Some(window) = app.get_webview_window("main") {
        window.navigate(url)?;
        let _ = window.set_focus();
        Ok(())
    } else {
        editor_window(app, port)
    }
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

pub fn start_window(app: &AppHandle, port: u16) -> Result<()> {
    let url: url::Url = format!("http://127.0.0.1:{port}/start?shell=tauri")
        .parse()
        .context("invalid start URL")?;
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

fn dialog_at(mut dialog: rfd::FileDialog, default: Option<String>) -> rfd::FileDialog {
    if let Some(default) = default {
        if let Some(name) = PathBuf::from(default).file_name() {
            dialog = dialog.set_file_name(name.to_string_lossy());
        }
    }
    dialog
}

fn with_start_dir(dialog: rfd::FileDialog, dir: Option<PathBuf>) -> rfd::FileDialog {
    match dir {
        Some(dir) => {
            let _ = std::fs::create_dir_all(&dir);
            dialog.set_directory(dir)
        }
        None => dialog,
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

fn documents_dir() -> Option<PathBuf> {
    home_dir().map(|home| home.join("Documents"))
}

fn projects_dir() -> Option<PathBuf> {
    documents_dir().map(|documents| documents.join("s2eProjects"))
}

fn outputs_dir() -> Option<PathBuf> {
    documents_dir().map(|documents| documents.join("s2eOutputs"))
}

fn with_epub_default(path: PathBuf) -> PathBuf {
    if path.extension().is_some() {
        path
    } else {
        path.with_extension("epub")
    }
}

fn with_s2e_default(path: PathBuf) -> PathBuf {
    if path.extension().is_some() {
        path
    } else {
        path.with_extension("S2E")
    }
}

#[cfg(test)]
mod tests {
    use tauri::utils::url::UrlPattern;

    #[test]
    fn the_editor_url_matches_the_remote_capability() {
        let pattern = "http://127.0.0.1:*".parse::<UrlPattern>().unwrap();
        let url = "http://127.0.0.1:57509/edit?shell=tauri".parse().unwrap();
        assert!(pattern.test(&url));
    }
}
