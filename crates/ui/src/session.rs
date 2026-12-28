//! Opens an editor session from a PDF or a `.S2E` bundle. The CLI and the
//! desktop app share this path so bundle detection, project reuse, page
//! selection and settings overrides cannot drift.

use std::io::Write;
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use score2ebook_core::bundle::read_bundle;
use score2ebook_core::model::ColorMode;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::skeleton_document;
use score2ebook_core::project::{
    fill_metadata, DetectionMode, Project, Settings, UiSettings, PROJECT_VERSION,
};
use score2ebook_core::recent::{self, ViewStore};
use score2ebook_core::selection::PageSelection;
use serde::Serialize;

use crate::editor::Editor;
use crate::http;

/// The kind of file a session starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Pdf,
    Bundle,
}

/// Command-line overrides applied after the project or the stored preferences
/// have been loaded, and before detection.
#[derive(Debug, Clone, Default)]
pub struct SettingsOverrides {
    pub dpi: Option<f32>,
    pub target_width_px: Option<u32>,
    pub screen_px_height: Option<u32>,
    pub color_mode: Option<ColorMode>,
    pub detection_mode: Option<DetectionMode>,
}

impl SettingsOverrides {
    pub fn apply(&self, settings: &mut Settings) {
        if let Some(value) = self.dpi {
            settings.dpi = value;
        }
        if let Some(value) = self.target_width_px {
            settings.target_width_px = value;
        }
        if let Some(value) = self.screen_px_height {
            settings.screen_px_height = value;
        }
        if let Some(value) = self.color_mode {
            settings.color_mode = value;
        }
        if let Some(value) = self.detection_mode {
            settings.detection_mode = value;
        }
    }
}

pub struct SessionRequest {
    pub source: PathBuf,
    pub pages: Option<String>,
    pub project: Option<PathBuf>,
    pub output: Option<PathBuf>,
    pub overrides: SettingsOverrides,
}

/// The start-screen description of a source path.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Suggestions {
    pub kind: SourceKind,
    pub pages: Option<u32>,
}

impl Suggestions {
    pub fn for_source(source: &Path) -> Result<Self> {
        let kind = source_kind(source)?;
        match kind {
            SourceKind::Bundle => Ok(Self { kind, pages: None }),
            SourceKind::Pdf => {
                let pdf = PdfDoc::open(source)?;
                Ok(Self {
                    kind,
                    pages: Some(pdf.page_count()? as u32),
                })
            }
        }
    }
}

pub struct Session {
    editor: Editor,
    /// Keeps the extracted bundle alive for as long as the editor serves.
    _temp: Option<tempfile::TempDir>,
    /// Browser downloads are built here, never next to the book.
    _downloads: tempfile::TempDir,
}

/// The view preferences and page a session restores from the recent state.
struct ViewState {
    ui: UiSettings,
    page: Option<u32>,
    store: Option<ViewStore>,
}

impl ViewState {
    /// Reads the global UI and the document's page from the config, when the
    /// caller supplies a path. Tests and library callers pass `None`.
    fn load(source: &Path, recent_path: Option<PathBuf>) -> Self {
        let Some(path) = recent_path else {
            return Self {
                ui: UiSettings::default(),
                page: None,
                store: None,
            };
        };
        let key = recent::canonical_key(source);
        let state = recent::load_at(&path);
        Self {
            ui: state.ui.clone(),
            page: state.last_page(source),
            store: Some(ViewStore::new(path, Some(key))),
        }
    }
}

impl Session {
    pub fn open(request: SessionRequest) -> Result<Self> {
        Self::open_with_recent(request, None)
    }

    /// Opens a session and restores its view state from `recent.json`. The CLI,
    /// the start screen and the desktop shell pass `recent::state_path()`.
    pub fn open_with_recent(
        request: SessionRequest,
        recent_path: Option<PathBuf>,
    ) -> Result<Self> {
        let output = normalize_output(request.output)?;
        let source = request.source.clone();
        let kind = source_kind(&source)?;
        let selection = match kind {
            SourceKind::Bundle => {
                if request.pages.is_some() {
                    bail!("--pages is not used with a .S2E bundle");
                }
                if request.project.is_some() {
                    bail!("--project is not used with a .S2E bundle");
                }
                if request.overrides.detection_mode.is_some() {
                    bail!("--mode is not used with a .S2E bundle");
                }
                None
            }
            SourceKind::Pdf => request
                .pages
                .as_deref()
                .map(PageSelection::parse)
                .transpose()?,
        };

        let view = ViewState::load(&source, recent_path);
        let downloads = tempfile::TempDir::new().context("creating a downloads directory")?;
        match kind {
            SourceKind::Pdf => open_pdf(
                &source,
                request.project,
                output,
                selection,
                &request.overrides,
                downloads,
                view,
            ),
            SourceKind::Bundle => open_bundle(&source, output, &request.overrides, downloads, view),
        }
    }

    pub fn editor_mut(&mut self) -> &mut Editor {
        &mut self.editor
    }

    pub fn source(&self) -> &str {
        self.editor.source()
    }

    pub fn serve(self, addr: SocketAddr) -> Result<()> {
        let listener = TcpListener::bind(addr)?;
        println!("edit: http://{}/", listener.local_addr()?);
        std::io::stdout().flush()?;
        self.serve_listener(listener)
    }

    pub fn serve_listener(self, listener: TcpListener) -> Result<()> {
        self.serve_listener_as(listener, score2ebook_core::sessions::SessionKind::Edit)
    }

    pub fn serve_listener_as(
        self,
        listener: TcpListener,
        kind: score2ebook_core::sessions::SessionKind,
    ) -> Result<()> {
        let port = listener.local_addr()?.port();
        let registration = score2ebook_core::sessions::register(
            score2ebook_core::sessions::SessionEntry {
                pid: std::process::id(),
                port,
                url: format!("http://127.0.0.1:{port}/edit"),
                kind,
                source: Some(self.source().to_owned()),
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
        let server = http::Server::start(listener)?;
        self.run_server(server)
    }

    /// Runs the editor owner loop on the calling thread until the server shuts
    /// down. The `Editor` never leaves the thread that created it.
    pub fn run_server(self, server: http::Server) -> Result<()> {
        let Session {
            mut editor,
            _temp,
            _downloads,
        } = self;
        let broadcaster = server.broadcaster();
        let result = server.run(|method, path, body, client| {
            let response = editor.respond_as(method, path, body, client);
            for event in editor.take_events() {
                broadcaster.broadcast_json(&event);
            }
            response
        });
        drop(_temp);
        drop(_downloads);
        result
    }
}

fn open_pdf(
    source: &Path,
    project: Option<PathBuf>,
    output: Option<PathBuf>,
    selection: Option<PageSelection>,
    overrides: &SettingsOverrides,
    downloads: tempfile::TempDir,
    view: ViewState,
) -> Result<Session> {
    let ViewState { ui, page, store } = view;
    let bundle = match project {
        Some(path) => {
            if !path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| extension.eq_ignore_ascii_case("s2e"))
            {
                bail!("project files are .S2E bundles; use `s2e bundle` to migrate a JSON");
            }
            if !path.exists() {
                bail!(
                    "the project bundle does not exist: {}; create it with `s2e bundle` or Save in the editor",
                    path.display()
                );
            }
            Some(path)
        }
        None => None,
    };
    let reused = match &bundle {
        Some(path) => Some(read_bundle(path)?.1),
        None => None,
    };
    let mut settings = reused
        .as_ref()
        .map_or_else(Settings::load_default, |project| project.settings.clone());
    overrides.apply(&mut settings);

    let pdf = PdfDoc::open(source)?;
    let detecting = reused.is_none();
    let (mut document, project_ui, series, translation) = match reused {
        Some(project) => (project.doc, project.ui, project.series, project.translation),
        None => (
            skeleton_document(&pdf, selection.as_ref())?,
            UiSettings::default(),
            None,
            None,
        ),
    };
    fill_metadata(&mut document, source);
    let mut ui = ui;
    if ui.is_empty() {
        ui = project_ui;
    }

    let detection = detecting.then(|| {
        let total = document.pages.len();
        crate::progress::Detection::start(
            source.to_path_buf(),
            settings.to_options(),
            selection.clone(),
            total,
        )
    });

    let editor = Editor::new(pdf, document, settings, None, output)
        .with_selection(selection)
        .with_ui(ui)
        .with_series(series)
        .with_translation(translation)
        .with_session_page(page)
        .with_view_store(store)
        .with_download_dir(downloads.path().to_path_buf());
    let editor = editor.with_detection_opt(detection);
    let editor = match bundle {
        Some(path) => editor.with_bundle(path, source.to_path_buf()),
        None => editor,
    };
    Ok(Session {
        editor,
        _temp: None,
        _downloads: downloads,
    })
}

fn open_bundle(
    source: &Path,
    output: Option<PathBuf>,
    overrides: &SettingsOverrides,
    downloads: tempfile::TempDir,
    view: ViewState,
) -> Result<Session> {
    let ViewState { ui, page, store } = view;
    let (bytes, project) = read_bundle(source)?;
    let temp = tempfile::TempDir::new().context("creating the bundle working directory")?;
    let pdf_path = temp.path().join("source.pdf");
    std::fs::write(&pdf_path, &bytes).with_context(|| format!("writing {}", pdf_path.display()))?;

    let mut settings = project.settings.clone();
    overrides.apply(&mut settings);
    let mut document = project.doc.clone();
    fill_metadata(&mut document, source);
    let selection = PageSelection::from_indices(
        &document.pages.iter().map(|page| page.index).collect::<Vec<_>>(),
    );
    let mut ui = ui;
    if ui.is_empty() {
        ui = project.ui.clone();
    }
    let project_path = temp.path().join("project.json");
    let series = project.series.clone();
    let translation = project.translation.clone();
    Project {
        version: PROJECT_VERSION,
        doc: document.clone(),
        settings: settings.clone(),
        ui: UiSettings::default(),
        series: series.clone(),
        translation: translation.clone(),
    }
    .save(&project_path)?;

    let pdf = PdfDoc::open(&pdf_path)?;
    let editor = Editor::new(pdf, document, settings, Some(project_path), output)
        .with_selection(Some(selection))
        .with_ui(ui)
        .with_series(series)
        .with_translation(translation)
        .with_session_page(page)
        .with_view_store(store)
        .with_download_dir(downloads.path().to_path_buf())
        .with_bundle(source.to_path_buf(), pdf_path);
    Ok(Session {
        editor,
        _temp: Some(temp),
        _downloads: downloads,
    })
}

fn source_kind(path: &Path) -> Result<SourceKind> {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some(extension) if extension.eq_ignore_ascii_case("pdf") => Ok(SourceKind::Pdf),
        Some(extension) if extension.eq_ignore_ascii_case("s2e") => Ok(SourceKind::Bundle),
        _ => bail!("unsupported source extension: {}", path.display()),
    }
}

fn normalize_output(path: Option<PathBuf>) -> Result<Option<PathBuf>> {
    let Some(path) = path else {
        return Ok(None);
    };
    match path.extension() {
        None => Ok(Some(path.with_extension("epub"))),
        Some(extension)
            if extension.eq_ignore_ascii_case("epub") || extension.eq_ignore_ascii_case("cbz") =>
        {
            Ok(Some(path))
        }
        Some(extension) => bail!(
            "the output must be .epub or .cbz, not .{}",
            extension.to_string_lossy()
        ),
    }
}
