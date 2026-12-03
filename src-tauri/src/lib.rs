//! Desktop shell: starts the editor server in its own thread and points a
//! Tauri window at it. The frontend is the same `crates/ui/assets` the CLI uses.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use anyhow::{Context, Result};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::detect_pages;
use score2ebook_core::project::{Project, Settings, PROJECT_VERSION};
use score2ebook_ui::editor::Editor;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let Some(source) = choose_source() else {
                app.handle().exit(0);
                return Ok(());
            };
            let Some(destination) = choose_destination(&source) else {
                app.handle().exit(0);
                return Ok(());
            };

            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || serve_editor(source, destination, sender));

            let Ok(port) = receiver.recv() else {
                app.handle().exit(1);
                return Ok(());
            };
            if port == 0 {
                app.handle().exit(1);
                return Ok(());
            }

            let url: url::Url = format!("http://127.0.0.1:{port}/edit")
                .parse()
                .context("invalid editor URL")?;
            tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::External(url))
                .title("s2eUI")
                .inner_size(1400.0, 900.0)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running the s2e app");
}

fn choose_source() -> Option<PathBuf> {
    if let Some(argument) = std::env::args().nth(1) {
        let path = PathBuf::from(argument);
        if path.is_file() {
            return Some(path);
        }
    }
    rfd::FileDialog::new()
        .add_filter("PDF", &["pdf"])
        .pick_file()
}

fn choose_destination(source: &Path) -> Option<PathBuf> {
    if let Some(argument) = std::env::args().nth(2) {
        return Some(with_epub_default(PathBuf::from(argument)));
    }

    let stem = source
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("book");
    rfd::FileDialog::new()
        .set_file_name(format!("{stem}.epub"))
        .add_filter("EPUB", &["epub"])
        .add_filter("CBZ", &["cbz"])
        .save_file()
        .map(with_epub_default)
}

fn with_epub_default(path: PathBuf) -> PathBuf {
    if path.extension().is_some() {
        path
    } else {
        path.with_extension("epub")
    }
}

fn serve_editor(pdf_path: PathBuf, out_path: PathBuf, sender: mpsc::Sender<u16>) {
    let outcome = (|| -> Result<()> {
        let project_path = out_path.with_extension("score2ebook.json");

        let pdf = PdfDoc::open(&pdf_path)?;
        let reused = if project_path.exists() {
            Some(Project::load(&project_path)?)
        } else {
            None
        };
        let settings = reused
            .as_ref()
            .map_or_else(Settings::default, |project| project.settings);
        let mut document = match reused {
            Some(project) => project.doc,
            None => detect_pages(&pdf, &settings.to_options(), None)?,
        };

        if document.source.is_empty() {
            document.source = pdf_path.display().to_string();
        }
        if document.meta.title.is_empty() {
            document.meta.title = pdf_path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("score2ebook")
                .to_owned();
        }

        Project {
            version: PROJECT_VERSION,
            doc: document.clone(),
            settings,
        }
        .save(&project_path)?;

        let mut editor = Editor::new(
            pdf,
            document,
            settings,
            Some(project_path),
            out_path,
        );
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        sender.send(listener.local_addr()?.port()).ok();
        score2ebook_ui::http::serve(listener, |method, path, body| {
            editor.respond(method, path, body)
        })
    })();

    if let Err(error) = outcome {
        eprintln!("s2e: {error:#}");
        sender.send(0).ok();
    }
}
