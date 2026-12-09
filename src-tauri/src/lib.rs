//! Desktop shell: starts the shared editor server and points a Tauri window at
//! it. The start screen and the editor are the same pages the CLI serves.

mod start;

use std::net::TcpListener;
use std::path::PathBuf;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            start::pick_bundle,
            start::pick_output,
            start::pick_source,
        ])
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
