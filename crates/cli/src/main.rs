use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use score2ebook_core::bundle::write_bundle;
use score2ebook_core::cbz::write_cbz;
use score2ebook_core::epub::write_epub;
use score2ebook_core::model::{ColorMode, Document};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{build_epub, cbz_pages, detect_pages, render_all, Options};
use score2ebook_core::project::{Project, Settings, PROJECT_VERSION};
use score2ebook_core::report;
use score2ebook_core::selection::PageSelection;

#[derive(Parser)]
#[command(name = "s2e", version, about = "Music-theory PDF to reflowable EPUB")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Convert a PDF or a .S2E project bundle into EPUB 3 and/or CBZ.
    Convert {
        /// Source PDF, or a .S2E project bundle that already carries the decisions.
        #[arg(value_name = "INPUT")]
        pdf: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(long, value_enum, default_value_t = Format::Epub)]
        format: Format,
        /// Render dpi for crops; defaults to the project's setting or 300.
        #[arg(long)]
        dpi: Option<f32>,
        /// Target crop width in pixels; defaults to 1400.
        #[arg(long)]
        target_width: Option<u32>,
        /// Screen height that drives the system merge budget; defaults to 1872.
        #[arg(long)]
        screen_height: Option<u32>,
        /// Save or reuse the JSON project; not used with a .S2E bundle.
        #[arg(long)]
        project: Option<PathBuf>,
        /// Reuse the decisions saved in --project instead of detecting again.
        #[arg(long)]
        reuse: bool,
        /// Convert only these physical pages, e.g. 1-10 or 12,40,45-48.
        /// Not used with a .S2E bundle, which already carries its page range.
        #[arg(long)]
        pages: Option<String>,
        /// Output colour: grayscale (default), srgb, or kaleido3 for a colour e-ink panel.
        #[arg(long, value_enum)]
        color_mode: Option<ColorArg>,
        #[arg(long)]
        report: Option<PathBuf>,
    },
    /// Pack a PDF and its project into a .S2E bundle.
    Bundle {
        #[arg(value_name = "PDF")]
        pdf: PathBuf,
        #[arg(long)]
        out: PathBuf,
        /// Project JSON to pack; defaults to the PDF's sidecar.
        #[arg(long)]
        project: Option<PathBuf>,
        /// Reuse the JSON project instead of detecting again.
        #[arg(long)]
        reuse: bool,
        /// Detect only these physical pages, e.g. 1-10 or 12,40,45-48.
        #[arg(long)]
        pages: Option<String>,
        #[arg(long)]
        dpi: Option<f32>,
        #[arg(long)]
        target_width: Option<u32>,
        #[arg(long)]
        screen_height: Option<u32>,
        #[arg(long, value_enum)]
        color_mode: Option<ColorArg>,
    },
    /// Open the local review editor for a PDF or a .S2E project bundle.
    Edit {
        /// Source PDF, or a .S2E project bundle that already carries the decisions.
        #[arg(value_name = "INPUT")]
        pdf: PathBuf,
        /// Save or reuse the JSON project; not used with a .S2E bundle.
        #[arg(long)]
        project: Option<PathBuf>,
        #[arg(long)]
        out: Option<PathBuf>,
        /// Detect only these physical pages, e.g. 1-10 or 12,40,45-48.
        /// Not used with a .S2E bundle, which already carries its page range.
        #[arg(long)]
        pages: Option<String>,
        #[arg(long, default_value_t = 0)]
        port: u16,
        #[arg(long)]
        dpi: Option<f32>,
        #[arg(long)]
        target_width: Option<u32>,
        #[arg(long)]
        screen_height: Option<u32>,
        /// Output colour: grayscale (default), srgb, or kaleido3 for a colour e-ink panel.
        #[arg(long, value_enum)]
        color_mode: Option<ColorArg>,
    },
    /// Open the desktop app (s2eUI); it asks for source and destination.
    Gui {
        /// Source PDF; the app asks for it when omitted.
        pdf: Option<PathBuf>,
        /// Destination output; the app asks for it when omitted.
        out: Option<PathBuf>,
    },
    /// Serve a local, read-only two-pane preview of a PDF or .S2E bundle.
    Preview {
        /// Source PDF, or a .S2E project bundle that already carries the decisions.
        #[arg(value_name = "INPUT")]
        pdf: PathBuf,
        /// Preview only these physical pages, e.g. 1-10 or 12,40,45-48.
        /// Not used with a .S2E bundle, which already carries its page range.
        #[arg(long)]
        pages: Option<String>,
        #[arg(long, default_value_t = 0)]
        port: u16,
        /// DPI for the PDF page images in the left pane.
        #[arg(long, default_value_t = 110.0)]
        dpi: f32,
        /// Output colour: grayscale (default), srgb, or kaleido3 for a colour e-ink panel.
        #[arg(long, value_enum)]
        color_mode: Option<ColorArg>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    Epub,
    Cbz,
    Both,
}

#[derive(Clone, Copy, ValueEnum)]
enum ColorArg {
    Grayscale,
    Srgb,
    Kaleido3,
}

impl From<ColorArg> for ColorMode {
    fn from(value: ColorArg) -> Self {
        match value {
            ColorArg::Grayscale => ColorMode::Grayscale,
            ColorArg::Srgb => ColorMode::Srgb,
            ColorArg::Kaleido3 => ColorMode::Kaleido3,
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    match Cli::parse().command {
        Command::Convert {
            pdf,
            out,
            format,
            dpi,
            target_width,
            screen_height,
            project,
            reuse,
            pages,
            color_mode,
            report: report_path,
        } => convert(
            pdf,
            out,
            format,
            dpi,
            target_width,
            screen_height,
            project,
            reuse,
            pages,
            color_mode,
            report_path,
        ),
        Command::Bundle {
            pdf,
            out,
            project,
            reuse,
            pages,
            dpi,
            target_width,
            screen_height,
            color_mode,
        } => bundle(
            pdf,
            out,
            project,
            reuse,
            pages,
            dpi,
            target_width,
            screen_height,
            color_mode,
        ),
        Command::Edit {
            pdf,
            project,
            out,
            pages,
            port,
            dpi,
            target_width,
            screen_height,
            color_mode,
        } => edit(
            pdf,
            project,
            out,
            pages,
            port,
            dpi,
            target_width,
            screen_height,
            color_mode,
        ),
        Command::Gui { pdf, out } => gui(pdf, out),
        Command::Preview {
            pdf,
            pages,
            port,
            dpi,
            color_mode,
        } => preview(pdf, pages, port, dpi, color_mode),
    }
}

#[allow(clippy::too_many_arguments)]
fn convert(
    pdf_path: PathBuf,
    out: PathBuf,
    format: Format,
    dpi: Option<f32>,
    target_width: Option<u32>,
    screen_height: Option<u32>,
    project_path: Option<PathBuf>,
    reuse: bool,
    pages: Option<String>,
    color_mode: Option<ColorArg>,
    report_path: Option<PathBuf>,
) -> Result<()> {
    let input_path = pdf_path.clone();
    if is_bundle(&input_path) && pages.is_some() {
        bail!("--pages is not used with a .S2E bundle");
    }
    if is_bundle(&input_path) && project_path.is_some() {
        bail!("--project is not used with a .S2E bundle");
    }
    let extracted = if is_bundle(&input_path) {
        Some(extract_bundle(&input_path)?)
    } else {
        None
    };
    let pdf_path = extracted
        .as_ref()
        .map_or_else(|| input_path.clone(), |(_, pdf, _)| pdf.clone());
    let doc = PdfDoc::open(&pdf_path)?;
    let selection = pages.as_deref().map(PageSelection::parse).transpose()?;

    let reusing = matches!(
        (&project_path, reuse),
        (Some(path), true) if path.exists()
    );
    if reusing && selection.is_some() {
        eprintln!("note: --pages is ignored with --reuse");
    }

    let reused = match extracted {
        Some((_, _, project)) => Some(project),
        None if reusing => Some(Project::load(
            project_path.as_ref().expect("checked above"),
        )?),
        None => None,
    };
    let mut settings = reused
        .as_ref()
        .map_or_else(Settings::load_default, |project: &Project| {
            project.settings.clone()
        });
    if let Some(value) = dpi {
        settings.dpi = value;
    }
    if let Some(value) = target_width {
        settings.target_width_px = value;
    }
    if let Some(value) = screen_height {
        settings.screen_px_height = value;
    }
    if let Some(mode) = color_mode {
        settings.color_mode = mode.into();
    }
    let options = settings.to_options();

    let mut document = if let Some(project) = reused {
        project.doc
    } else {
        detect_pages(&doc, &options, selection.as_ref())?
    };

    fill_metadata(&mut document, &input_path);

    let crops = render_all(&doc, &document, &options)?;

    if matches!(format, Format::Epub | Format::Both) {
        let mut book = build_epub(&document, &crops)?;
        book.style = score2ebook_core::epub::style_sheet(&settings.text);
        let epub_path = if format == Format::Both {
            out.with_extension("epub")
        } else {
            out.clone()
        };
        write_epub(&book, &epub_path).context("writing EPUB")?;
    }

    if matches!(format, Format::Cbz | Format::Both) {
        let images = cbz_pages(&document, &crops)?;
        let cbz_path = if format == Format::Both {
            out.with_extension("cbz")
        } else {
            out.clone()
        };
        write_cbz(&images, &cbz_path).context("writing CBZ")?;
    }

    if let Some(path) = project_path {
        Project {
            version: PROJECT_VERSION,
            doc: document.clone(),
            settings,
            ui: Default::default(),
        }
        .save(&path)?;
    }

    if let Some(path) = report_path {
        let summary = report::summary(&document);
        std::fs::write(&path, serde_json::to_string_pretty(&summary)?)
            .with_context(|| format!("writing {}", path.display()))?;
        if !summary.unresolved_pages.is_empty() {
            eprintln!("{} pages pending review", summary.unresolved_pages.len());
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn bundle(
    pdf_path: PathBuf,
    out: PathBuf,
    project_path: Option<PathBuf>,
    reuse: bool,
    pages: Option<String>,
    dpi: Option<f32>,
    target_width: Option<u32>,
    screen_height: Option<u32>,
    color_mode: Option<ColorArg>,
) -> Result<()> {
    if is_bundle(&pdf_path) {
        bail!("{} is already a .S2E bundle", pdf_path.display());
    }
    if !out
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("s2e"))
    {
        bail!("--out must end in .s2e");
    }

    let project_path = project_path.unwrap_or_else(|| pdf_path.with_extension("score2ebook.json"));
    let selection = pages.as_deref().map(PageSelection::parse).transpose()?;
    let reusing = reuse && project_path.exists();
    if reusing && selection.is_some() {
        eprintln!("note: --pages is ignored with --reuse");
    }

    let reused = if reusing {
        Some(Project::load(&project_path)?)
    } else {
        None
    };
    let mut settings = reused
        .as_ref()
        .map_or_else(Settings::load_default, |project| project.settings.clone());
    if let Some(value) = dpi {
        settings.dpi = value;
    }
    if let Some(value) = target_width {
        settings.target_width_px = value;
    }
    if let Some(value) = screen_height {
        settings.screen_px_height = value;
    }
    if let Some(mode) = color_mode {
        settings.color_mode = mode.into();
    }

    let pdf = PdfDoc::open(&pdf_path)?;
    let (mut document, ui) = match reused {
        Some(project) => (project.doc, project.ui),
        None => (
            detect_pages(&pdf, &settings.to_options(), selection.as_ref())?,
            Default::default(),
        ),
    };
    fill_metadata(&mut document, &pdf_path);

    let project = Project {
        version: PROJECT_VERSION,
        doc: document,
        settings,
        ui,
    };
    project.save(&project_path)?;
    let bytes = std::fs::read(&pdf_path)?;
    write_bundle(&out, &bytes, &project)
}

#[allow(clippy::too_many_arguments)]
fn edit(
    pdf_path: PathBuf,
    project: Option<PathBuf>,
    out: Option<PathBuf>,
    pages: Option<String>,
    port: u16,
    dpi: Option<f32>,
    target_width: Option<u32>,
    screen_height: Option<u32>,
    color_mode: Option<ColorArg>,
) -> Result<()> {
    let input_path = pdf_path.clone();
    if is_bundle(&input_path) && pages.is_some() {
        bail!("--pages is not used with a .S2E bundle");
    }
    if is_bundle(&input_path) && project.is_some() {
        bail!("--project is not used with a .S2E bundle");
    }
    let extracted = if is_bundle(&input_path) {
        Some(extract_bundle(&input_path)?)
    } else {
        None
    };
    let bundle_dir = extracted.as_ref().map(|(dir, _, _)| dir.clone());
    let pdf_path = extracted
        .as_ref()
        .map_or_else(|| input_path.clone(), |(_, pdf, _)| pdf.clone());

    let project_path = match &bundle_dir {
        Some(dir) => dir.join("project.json"),
        None => project.unwrap_or_else(|| input_path.with_extension("score2ebook.json")),
    };
    let out_path = out.unwrap_or_else(|| input_path.with_extension("epub"));
    let selection = pages.as_deref().map(PageSelection::parse).transpose()?;

    let pdf = PdfDoc::open(&pdf_path)?;
    let reused = match extracted {
        Some((_, _, project)) => Some(project),
        None if project_path.exists() => Some(Project::load(&project_path)?),
        None => None,
    };
    let ui = reused
        .as_ref()
        .map(|project| project.ui.clone())
        .unwrap_or_default();

    let mut settings = reused
        .as_ref()
        .map_or_else(Settings::load_default, |project| project.settings.clone());
    if let Some(value) = dpi {
        settings.dpi = value;
    }
    if let Some(value) = target_width {
        settings.target_width_px = value;
    }
    if let Some(value) = screen_height {
        settings.screen_px_height = value;
    }
    if let Some(mode) = color_mode {
        settings.color_mode = mode.into();
    }

    let mut document = match reused {
        Some(project) => project.doc,
        None => detect_pages(&pdf, &settings.to_options(), selection.as_ref())?,
    };
    fill_metadata(&mut document, &input_path);

    Project {
        version: PROJECT_VERSION,
        doc: document.clone(),
        settings: settings.clone(),
        ui: ui.clone(),
    }
    .save(&project_path)?;

    let mut editor = score2ebook_ui::editor::Editor::new(
        pdf,
        document,
        settings,
        Some(project_path.clone()),
        out_path,
    )
    .with_selection(selection)
    .with_ui(ui);
    if let Some(dir) = &bundle_dir {
        editor = editor.with_bundle(input_path.clone(), dir.join("source.pdf"));
    }

    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    editor.serve(addr)
}

fn gui(pdf: Option<PathBuf>, out: Option<PathBuf>) -> Result<()> {
    if out.is_some() && pdf.is_none() {
        bail!("--out requires the source PDF");
    }
    let app = find_gui_app()?;

    let mut command = if cfg!(target_os = "macos") {
        let mut command = std::process::Command::new("open");
        command.arg(&app);
        if pdf.is_some() {
            command.arg("--args");
        }
        command
    } else {
        std::process::Command::new(&app)
    };
    if let Some(pdf) = pdf {
        command.arg(pdf);
    }
    if let Some(out) = out {
        command.arg(out);
    }

    let status = command
        .status()
        .with_context(|| format!("launching {}", app.display()))?;
    if !status.success() {
        bail!("s2eUI exited with {status}");
    }
    Ok(())
}

fn find_gui_app() -> Result<PathBuf> {
    if !cfg!(target_os = "macos") {
        return Ok(PathBuf::from("s2eUI"));
    }

    let mut candidates = Vec::new();
    if let Ok(executable) = std::env::current_exe() {
        if let Some(directory) = executable.parent() {
            candidates.push(directory.join("bundle/macos/s2eUI.app"));
        }
    }
    candidates.push(PathBuf::from("/Applications/s2eUI.app"));
    if let Some(home) = std::env::var_os("HOME") {
        candidates.push(PathBuf::from(home).join("Applications/s2eUI.app"));
    }

    for candidate in &candidates {
        if candidate.is_dir() {
            return Ok(candidate.clone());
        }
    }

    bail!(
        "s2eUI.app not found (looked in {}); build it with `bunx tauri build` \
         or install it, or use `s2e edit` for the browser editor",
        candidates
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn preview(
    pdf_path: PathBuf,
    pages: Option<String>,
    port: u16,
    dpi: f32,
    color_mode: Option<ColorArg>,
) -> Result<()> {
    let input_path = pdf_path.clone();
    if is_bundle(&input_path) && pages.is_some() {
        bail!("--pages is not used with a .S2E bundle");
    }
    let extracted = if is_bundle(&input_path) {
        Some(extract_bundle(&input_path)?)
    } else {
        None
    };
    let pdf_path = extracted
        .as_ref()
        .map_or_else(|| input_path.clone(), |(_, pdf, _)| pdf.clone());
    let pdf = PdfDoc::open(&pdf_path)?;
    // Build the book exactly as `convert` would: the preview must show the real
    // output crops, not a lower-resolution version. `dpi` only affects the PDF
    // page images in the left pane.
    let mut options = Options::default();
    if let Some(mode) = color_mode {
        options.color_mode = mode.into();
    }
    if let Some((_, _, project)) = &extracted {
        options = project.settings.to_options();
        if let Some(mode) = color_mode {
            options.color_mode = mode.into();
        }
    }
    let selection = pages.as_deref().map(PageSelection::parse).transpose()?;

    let mut document = match &extracted {
        Some((_, _, project)) => project.doc.clone(),
        None => detect_pages(&pdf, &options, selection.as_ref())?,
    };
    fill_metadata(&mut document, &input_path);

    let crops = render_all(&pdf, &document, &options)?;
    let book = build_epub(&document, &crops)?;
    let ui = extracted
        .as_ref()
        .map(|(_, _, project)| project.ui.clone())
        .unwrap_or_default();
    let preview = score2ebook_ui::Preview::new(pdf, document, book, dpi).with_ui(ui);
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    preview.serve(addr)
}

/// Extracts a `.S2E` bundle into a per-process temp directory. The caller keeps
/// the directory alive for as long as the PDF is open.
fn extract_bundle(path: &Path) -> Result<(PathBuf, PathBuf, Project)> {
    let (bytes, project) = score2ebook_core::bundle::read_bundle(path)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    let dir = std::env::temp_dir().join(format!("score2ebook-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let pdf = dir.join("source.pdf");
    std::fs::write(&pdf, bytes)?;
    Ok((dir, pdf, project))
}

fn is_bundle(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("s2e"))
}

fn fill_metadata(document: &mut Document, pdf_path: &Path) {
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
}
