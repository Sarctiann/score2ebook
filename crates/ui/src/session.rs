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
use score2ebook_core::pipeline::detect_pages;
use score2ebook_core::project::{fill_metadata, Project, Settings, PROJECT_VERSION};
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
    }
}

pub struct SessionRequest {
    pub source: PathBuf,
    pub pages: Option<String>,
    pub project: Option<PathBuf>,
    pub output: PathBuf,
    pub overrides: SettingsOverrides,
}

/// The start-screen defaults for a source path.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Suggestions {
    pub kind: SourceKind,
    pub pages: Option<u32>,
    pub project: Option<PathBuf>,
    pub project_exists: bool,
    pub output: PathBuf,
}

impl Suggestions {
    pub fn for_source(source: &Path) -> Result<Self> {
        let kind = source_kind(source)?;
        let output = source.with_extension("epub");
        match kind {
            SourceKind::Bundle => Ok(Self {
                kind,
                pages: None,
                project: None,
                project_exists: false,
                output,
            }),
            SourceKind::Pdf => {
                let pdf = PdfDoc::open(source)?;
                Ok(Self {
                    kind,
                    pages: Some(pdf.page_count()? as u32),
                    project: Some(source.with_extension("score2ebook.json")),
                    project_exists: source.with_extension("score2ebook.json").exists(),
                    output,
                })
            }
        }
    }
}

pub struct Session {
    editor: Editor,
    /// Keeps the extracted bundle alive for as long as the editor serves.
    _temp: Option<tempfile::TempDir>,
}

impl Session {
    pub fn open(request: SessionRequest) -> Result<Self> {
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
                None
            }
            SourceKind::Pdf => request
                .pages
                .as_deref()
                .map(PageSelection::parse)
                .transpose()?,
        };

        match kind {
            SourceKind::Pdf => open_pdf(
                &source,
                request.project,
                output,
                selection,
                &request.overrides,
            ),
            SourceKind::Bundle => open_bundle(&source, output, &request.overrides),
        }
    }

    pub fn editor_mut(&mut self) -> &mut Editor {
        &mut self.editor
    }

    pub fn serve(self, addr: SocketAddr) -> Result<()> {
        let listener = TcpListener::bind(addr)?;
        println!("edit: http://{}/", listener.local_addr()?);
        std::io::stdout().flush()?;
        self.serve_listener(listener)
    }

    pub fn serve_listener(mut self, listener: TcpListener) -> Result<()> {
        http::serve(listener, |method, path, body| {
            self.editor.respond(method, path, body)
        })
    }
}

fn open_pdf(
    source: &Path,
    project: Option<PathBuf>,
    output: PathBuf,
    selection: Option<PageSelection>,
    overrides: &SettingsOverrides,
) -> Result<Session> {
    let project_path = project.unwrap_or_else(|| source.with_extension("score2ebook.json"));
    let reused = if project_path.exists() {
        Some(Project::load(&project_path)?)
    } else {
        None
    };
    let mut settings = reused
        .as_ref()
        .map_or_else(Settings::load_default, |project| project.settings.clone());
    overrides.apply(&mut settings);

    let pdf = PdfDoc::open(source)?;
    let (mut document, ui) = match reused {
        Some(project) => (project.doc, project.ui),
        None => (
            detect_pages(&pdf, &settings.to_options(), selection.as_ref())?,
            Default::default(),
        ),
    };
    fill_metadata(&mut document, source);
    Project {
        version: PROJECT_VERSION,
        doc: document.clone(),
        settings: settings.clone(),
        ui: ui.clone(),
    }
    .save(&project_path)?;

    let editor = Editor::new(pdf, document, settings, Some(project_path), output)
        .with_selection(selection)
        .with_ui(ui);
    Ok(Session {
        editor,
        _temp: None,
    })
}

fn open_bundle(source: &Path, output: PathBuf, overrides: &SettingsOverrides) -> Result<Session> {
    let (bytes, project) = read_bundle(source)?;
    let temp = tempfile::TempDir::new().context("creating the bundle working directory")?;
    let pdf_path = temp.path().join("source.pdf");
    std::fs::write(&pdf_path, &bytes).with_context(|| format!("writing {}", pdf_path.display()))?;

    let mut settings = project.settings.clone();
    overrides.apply(&mut settings);
    let mut document = project.doc.clone();
    fill_metadata(&mut document, source);
    let ui = project.ui.clone();
    let project_path = temp.path().join("project.json");
    Project {
        version: PROJECT_VERSION,
        doc: document.clone(),
        settings: settings.clone(),
        ui: ui.clone(),
    }
    .save(&project_path)?;

    let pdf = PdfDoc::open(&pdf_path)?;
    let editor = Editor::new(pdf, document, settings, Some(project_path), output)
        .with_ui(ui)
        .with_bundle(source.to_path_buf(), pdf_path);
    Ok(Session {
        editor,
        _temp: Some(temp),
    })
}

fn source_kind(path: &Path) -> Result<SourceKind> {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some(extension) if extension.eq_ignore_ascii_case("pdf") => Ok(SourceKind::Pdf),
        Some(extension) if extension.eq_ignore_ascii_case("s2e") => Ok(SourceKind::Bundle),
        _ => bail!("unsupported source extension: {}", path.display()),
    }
}

fn normalize_output(path: PathBuf) -> Result<PathBuf> {
    match path.extension() {
        None => Ok(path.with_extension("epub")),
        Some(extension)
            if extension.eq_ignore_ascii_case("epub") || extension.eq_ignore_ascii_case("cbz") =>
        {
            Ok(path)
        }
        Some(extension) => bail!(
            "the output must be .epub or .cbz, not .{}",
            extension.to_string_lossy()
        ),
    }
}
