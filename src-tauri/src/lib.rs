//! Desktop shell: starts the shared editor server and points a Tauri window at
//! it. The start screen and the editor are the same pages the CLI serves.

mod start;

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{Emitter, Manager};

/// Whether the editor page holds changes that are not in a bundle yet, and
/// whether it is listening for the close request. The page mirrors its dirty
/// dot here and arms the guard once its listener is registered, so a window
/// close can be intercepted without ever trapping the user.
struct NativeState {
    dirty: AtomicBool,
    armed: AtomicBool,
}

#[tauri::command]
fn set_dirty(dirty: bool, state: tauri::State<NativeState>) {
    state.dirty.store(dirty, Ordering::Relaxed);
}

#[tauri::command]
fn arm_close_guard(state: tauri::State<NativeState>) {
    state.armed.store(true, Ordering::Relaxed);
}

/// Closes the window from the page, bypassing the close guard after the user
/// has saved or chosen to leave.
#[tauri::command]
fn close_now(window: tauri::Window, state: tauri::State<NativeState>) -> Result<(), String> {
    state.dirty.store(false, Ordering::Relaxed);
    window.destroy().map_err(|error| error.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .manage(NativeState {
            dirty: AtomicBool::new(false),
            armed: AtomicBool::new(false),
        })
        .invoke_handler(tauri::generate_handler![
            start::pick_bundle,
            start::pick_output,
            start::pick_source,
            set_dirty,
            arm_close_guard,
            close_now,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<NativeState>();
                if state.armed.load(Ordering::Relaxed) && state.dirty.load(Ordering::Relaxed) {
                    // The page always answers: it asks to save, then calls
                    // `close_now`. Without an armed listener the close proceeds.
                    api.prevent_close();
                    let _ = window.emit("s2e-close-requested", ());
                }
            }
        })
        .setup(|app| {
            if let Ok(resources) = app.path().resource_dir() {
                let tool = resources.join("tesseract");
                if tool.join("bin").exists() {
                    score2ebook_core::ocr::configure(tool);
                }
            }
            let mut arguments = std::env::args().skip(1);
            let source = arguments.next().map(PathBuf::from);
            let output = arguments.next().map(PathBuf::from);
            if let Some(source) = source {
                if source.is_file() {
                    match start::open_blocking(app.handle(), source, output) {
                        Ok(()) => return Ok(()),
                        Err(error) => {
                            eprintln!("s2e: {error:#}");
                            app.handle().exit(1);
                            return Ok(());
                        }
                    }
                }
            }

            let listener = match TcpListener::bind(("127.0.0.1", 0)) {
                Ok(listener) => listener,
                Err(error) => {
                    eprintln!("s2e: binding the start server: {error}");
                    app.handle().exit(1);
                    return Ok(());
                }
            };
            let port = match listener.local_addr() {
                Ok(addr) => addr.port(),
                Err(error) => {
                    eprintln!("s2e: reading the start port: {error}");
                    app.handle().exit(1);
                    return Ok(());
                }
            };
            std::thread::spawn(move || {
                if let Err(error) =
                    score2ebook_ui::launcher::Launcher::new(true).serve_listener(listener)
                {
                    eprintln!("s2e: {error:#}");
                }
            });

            if let Err(error) = start::start_window(app.handle(), port) {
                eprintln!("s2e: {error:#}");
                app.handle().exit(1);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building the s2e app");

    app.run(|app, event| {
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Opened { urls } = event {
            for url in urls {
                if let Ok(path) = url.to_file_path() {
                    if path.extension().is_some_and(|extension| {
                        extension.eq_ignore_ascii_case("s2e")
                            || extension.eq_ignore_ascii_case("pdf")
                    }) {
                        start::open_async(app.clone(), path);
                    }
                }
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (app, event);
    });
}
