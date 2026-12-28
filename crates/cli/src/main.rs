use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use score2ebook_core::bundle::{read_bundle, write_bundle};
use score2ebook_core::cbz::write_cbz;
use score2ebook_core::epub::write_epub;
use score2ebook_core::model::ColorMode;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{
    build_epub, cbz_pages, detect_pages, detect_pages_resolved, render_all, Options,
};
use score2ebook_core::project::{DetectionMode, Project, Settings, PROJECT_VERSION};
use score2ebook_core::report;
use score2ebook_core::selection::PageSelection;
use score2ebook_ui::session::{Session, SessionRequest, SettingsOverrides};

mod api;
mod open;
mod skills;
mod slices;

#[derive(Parser)]
#[command(
    name = "s2e",
    version,
    about = "Music-theory PDF to reflowable EPUB",
    arg_required_else_help = true
)]
struct Cli {
    /// Install the embedded agent skills into TARGET or an auto-detected location.
    #[arg(long, num_args = 0..=1, value_name = "TARGET")]
    get_skills: Option<Option<PathBuf>>,
    /// Replace existing skill files that differ from the embedded bundle.
    #[arg(long, requires = "get_skills")]
    force: bool,
    #[command(subcommand)]
    command: Option<Command>,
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
        /// Save or reuse the .S2E project; not used with a .S2E input.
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
        /// Detection mode for PDF input: auto (default), music or book.
        /// Not used with a .S2E bundle.
        #[arg(long, value_enum)]
        mode: Option<DetectionModeArg>,
        #[arg(long)]
        report: Option<PathBuf>,
    },
    /// Pack a PDF and its project into a .S2E bundle.
    Bundle {
        #[arg(value_name = "PDF")]
        pdf: PathBuf,
        #[arg(long)]
        out: PathBuf,
        /// Existing JSON project to migrate into the bundle.
        #[arg(long)]
        project: Option<PathBuf>,
        /// Accepted for compatibility; an existing --project is always reused.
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
        /// Detection mode for PDF input: auto (default), music or book.
        /// Not used with a .S2E bundle.
        #[arg(long, value_enum)]
        mode: Option<DetectionModeArg>,
    },
    /// Open the review editor; without a source it serves the browser start screen.
    Edit {
        /// Source PDF, or a .S2E project bundle that already carries the decisions.
        #[arg(value_name = "INPUT")]
        pdf: Option<PathBuf>,
        /// Existing .S2E project to open; not used with a .S2E source.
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
        /// Detection mode for PDF input: auto (default), music or book.
        /// Not used with a .S2E bundle.
        #[arg(long, value_enum)]
        mode: Option<DetectionModeArg>,
    },
    /// Open the GUI for the newest live interactive session.
    Open {
        /// List live sessions instead of opening one.
        #[arg(long)]
        list: bool,
        /// Print the selected URL instead of opening a browser.
        #[arg(long)]
        print: bool,
        /// Select a live session by port.
        #[arg(long)]
        port: Option<u16>,
    },
    /// Open the desktop app (s2eUI); it asks for source and destination.
    Gui {
        /// Source PDF; the app asks for it when omitted.
        pdf: Option<PathBuf>,
        /// Destination output; the app asks for it when omitted.
        out: Option<PathBuf>,
    },
    /// Access the editor headlessly: one-shot, JSON-lines, or a human REPL.
    Api(api::ApiOptions),
    /// Serve the Model Context Protocol over stdio for live sessions.
    Mcp,
    /// Split a PDF or plain .S2E project into progressive .S2E slices.
    Split {
        /// Source PDF, or a plain .S2E project bundle.
        #[arg(value_name = "INPUT")]
        input: PathBuf,
        /// Directory that receives the slice bundles.
        #[arg(long, value_name = "DIR")]
        out_dir: Option<PathBuf>,
        /// Target pages per slice.
        #[arg(long, value_name = "N")]
        pages_per_slice: u32,
        /// 1-based physical page where the first slice starts.
        #[arg(long, value_name = "PAGE")]
        start_page: Option<u32>,
        /// Previous slice bundle when continuing a progressive split.
        #[arg(long, value_name = "SLICE.S2E")]
        previous: Option<PathBuf>,
        /// Stop after this many slices.
        #[arg(long, value_name = "N")]
        count: Option<u32>,
        /// Detect only these physical pages, e.g. 1-10 or 12,40,45-48.
        /// Not used with a .S2E bundle.
        #[arg(long)]
        pages: Option<String>,
        /// Render dpi for crops; defaults to the project's setting or 300.
        #[arg(long)]
        dpi: Option<f32>,
        /// Target crop width in pixels; defaults to 1400.
        #[arg(long)]
        target_width: Option<u32>,
        /// Screen height that drives the system merge budget; defaults to 1872.
        #[arg(long)]
        screen_height: Option<u32>,
        /// Output colour: grayscale (default), srgb, or kaleido3 for a colour e-ink panel.
        #[arg(long, value_enum)]
        color_mode: Option<ColorArg>,
        /// Detection mode for PDF input: auto (default), music or book.
        /// Not used with a .S2E bundle.
        #[arg(long, value_enum)]
        mode: Option<DetectionModeArg>,
    },
    /// Merge .S2E slices back into one plain .S2E project.
    Merge {
        /// Slice bundles produced by `s2e split`.
        #[arg(value_name = "SLICE", required = true)]
        slices: Vec<PathBuf>,
        /// Output plain .S2E bundle.
        #[arg(long, value_name = "BUNDLE.S2E")]
        out: PathBuf,
        /// What to do when overlapping pages differ.
        #[arg(long, value_enum, default_value_t = ConflictArg::Error)]
        on_conflict: ConflictArg,
        /// Merge even when the slices carry different source PDFs.
        #[arg(long)]
        force: bool,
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

#[derive(Clone, Copy, Debug, ValueEnum)]
enum ColorArg {
    Grayscale,
    Srgb,
    Kaleido3,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum ConflictArg {
    Error,
    First,
    Last,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
enum DetectionModeArg {
    Auto,
    Music,
    Book,
}

impl From<DetectionModeArg> for DetectionMode {
    fn from(value: DetectionModeArg) -> Self {
        match value {
            DetectionModeArg::Auto => Self::Auto,
            DetectionModeArg::Music => Self::Music,
            DetectionModeArg::Book => Self::Book,
        }
    }
}

impl From<ConflictArg> for score2ebook_core::series::MergeConflict {
    fn from(value: ConflictArg) -> Self {
        match value {
            ConflictArg::Error => Self::Error,
            ConflictArg::First => Self::First,
            ConflictArg::Last => Self::Last,
        }
    }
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
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode> {
    score2ebook_core::ocr::configure_next_to_exe();
    let cli = Cli::parse();
    if let Some(target) = cli.get_skills {
        if cli.command.is_some() || target.as_deref().is_some_and(is_bare_subcommand) {
            bail!("--get-skills cannot be combined with a subcommand");
        }
        skills::install(target.as_deref(), cli.force)?;
        return Ok(ExitCode::SUCCESS);
    }
    let Some(command) = cli.command else {
        bail!("a subcommand is required; try `s2e --help`");
    };
    match command {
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
            mode,
            report: report_path,
        } => {
            convert(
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
                mode.map(Into::into),
                report_path,
            )?;
            Ok(ExitCode::SUCCESS)
        }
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
            mode,
        } => {
            bundle(
                pdf,
                out,
                project,
                reuse,
                pages,
                dpi,
                target_width,
                screen_height,
                color_mode,
                mode.map(Into::into),
            )?;
            Ok(ExitCode::SUCCESS)
        }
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
            mode,
        } => {
            edit(
                pdf,
                project,
                out,
                pages,
                port,
                dpi,
                target_width,
                screen_height,
                color_mode,
                mode.map(Into::into),
            )?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Open { list, print, port } => {
            open_sessions(list, print, port)?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Gui { pdf, out } => {
            gui(pdf, out)?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Api(options) => api::run(options),
        Command::Mcp => {
            score2ebook_mcp::run_stdio()?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Split {
            input,
            out_dir,
            pages_per_slice,
            start_page,
            previous,
            count,
            pages,
            dpi,
            target_width,
            screen_height,
            color_mode,
            mode,
        } => {
            slices::split(slices::SplitRequest {
                input,
                out_dir,
                pages_per_slice,
                count,
                start_page,
                previous,
                pages,
                dpi,
                target_width,
                screen_height,
                color_mode: color_mode.map(Into::into),
                detection_mode: mode.map(Into::into),
            })?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Merge {
            slices,
            out,
            on_conflict,
            force,
        } => {
            slices::merge(slices::MergeRequest {
                slices,
                out,
                on_conflict: on_conflict.into(),
                force,
            })?;
            Ok(ExitCode::SUCCESS)
        }
        Command::Preview {
            pdf,
            pages,
            port,
            dpi,
            color_mode,
        } => {
            preview(pdf, pages, port, dpi, color_mode)?;
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn is_bare_subcommand(path: &Path) -> bool {
    path.components().count() == 1
        && matches!(
            path.to_string_lossy().as_ref(),
            "convert"
                | "bundle"
                | "edit"
                | "gui"
                | "open"
                | "api"
                | "mcp"
                | "split"
                | "merge"
                | "preview"
                | "help"
        )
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
    detection_mode: Option<DetectionMode>,
    report_path: Option<PathBuf>,
) -> Result<()> {
    let input_path = pdf_path.clone();
    if is_bundle(&input_path) && detection_mode.is_some() {
        bail!("--mode is not used with a .S2E bundle");
    }
    if is_bundle(&input_path) && pages.is_some() {
        bail!("--pages is not used with a .S2E bundle");
    }
    if is_bundle(&input_path) && project_path.is_some() {
        bail!("--project is not used with a .S2E bundle");
    }
    if project_path.as_ref().is_some_and(|path| {
        !path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("s2e"))
    }) {
        bail!("--project must be a .S2E bundle; use `s2e bundle` to migrate a JSON");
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
        None if reusing => Some(read_bundle(project_path.as_ref().expect("checked above"))?.1),
        None => None,
    };
    let ui = reused
        .as_ref()
        .map_or_else(Default::default, |project| project.ui.clone());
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
    if let Some(mode) = detection_mode {
        settings.detection_mode = mode;
    }
    let options = settings.to_options();

    let mut document = if let Some(project) = reused {
        project.doc
    } else {
        let detected = detect_pages_resolved(&doc, &options, selection.as_ref(), &mut |_| {})?;
        settings.detection_mode = detected.mode;
        detected.doc
    };

    score2ebook_core::project::fill_metadata(&mut document, &input_path);

    let crops = render_all(&doc, &document, &options)?;

    if matches!(format, Format::Epub | Format::Both) {
        let mut book = build_epub(&document, &crops, &settings.language)?;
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
        let project = Project {
            version: PROJECT_VERSION,
            doc: document.clone(),
            settings,
            ui,
            series: None,
            translation: None,
        };
        let pdf = std::fs::read(&pdf_path)?;
        write_bundle(&path, &pdf, &project)?;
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
    _reuse: bool,
    pages: Option<String>,
    dpi: Option<f32>,
    target_width: Option<u32>,
    screen_height: Option<u32>,
    color_mode: Option<ColorArg>,
    detection_mode: Option<DetectionMode>,
) -> Result<()> {
    if is_bundle(&pdf_path) {
        if detection_mode.is_some() {
            bail!("--mode is not used with a .S2E bundle");
        }
        bail!("{} is already a .S2E bundle", pdf_path.display());
    }
    if !out
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("s2e"))
    {
        bail!("--out must end in .s2e");
    }

    let selection = pages.as_deref().map(PageSelection::parse).transpose()?;
    let reusing = project_path.as_ref().is_some_and(|path| path.exists());
    if reusing && selection.is_some() {
        eprintln!("note: --pages is ignored when --project exists");
    }

    let reused = match &project_path {
        Some(path) if path.exists() => Some(Project::load(path)?),
        _ => None,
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
    if let Some(mode) = detection_mode {
        settings.detection_mode = mode;
    }

    let pdf = PdfDoc::open(&pdf_path)?;
    let (mut document, ui) = match reused {
        Some(project) => (project.doc, project.ui),
        None => {
            let detected = detect_pages_resolved(
                &pdf,
                &settings.to_options(),
                selection.as_ref(),
                &mut |_| {},
            )?;
            settings.detection_mode = detected.mode;
            (detected.doc, Default::default())
        }
    };
    score2ebook_core::project::fill_metadata(&mut document, &pdf_path);

    let project = Project {
        version: PROJECT_VERSION,
        doc: document,
        settings,
        ui,
        series: None,
        translation: None,
    };
    let bytes = std::fs::read(&pdf_path)?;
    write_bundle(&out, &bytes, &project)
}


fn open_sessions(list: bool, print: bool, port: Option<u16>) -> Result<()> {
    if list && (print || port.is_some()) {
        bail!("--list cannot be combined with --print or --port");
    }
    let live = score2ebook_core::sessions::live_sessions();
    if list {
        for entry in live {
            let kind = match entry.kind {
                score2ebook_core::sessions::SessionKind::Edit => "edit",
                score2ebook_core::sessions::SessionKind::Launcher => "launcher",
                score2ebook_core::sessions::SessionKind::Preview => "preview",
                score2ebook_core::sessions::SessionKind::Api => "api",
                score2ebook_core::sessions::SessionKind::Desktop => "desktop",
            };
            let source = entry.source.as_deref().unwrap_or("-");
            println!(
                "{kind}\t{}\t{}\t{source}\t{}",
                entry.pid, entry.port, entry.url
            );
        }
        return Ok(());
    }
    let entry = match port {
        Some(port) => live
            .into_iter()
            .find(|entry| entry.port == port)
            .ok_or_else(|| anyhow::anyhow!("no live s2e session on port {port}"))?,
        None => live
            .into_iter()
            .next()
            .ok_or_else(|| anyhow::anyhow!("no live s2e sessions"))?,
    };
    if print {
        println!("{}", entry.url);
        return Ok(());
    }
    if let Err(error) = open::browser(&entry.url) {
        bail!("could not open {}: {error:#}", entry.url);
    }
    println!("opened: {}", entry.url);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn edit(
    pdf_path: Option<PathBuf>,
    project: Option<PathBuf>,
    out: Option<PathBuf>,
    pages: Option<String>,
    port: u16,
    dpi: Option<f32>,
    target_width: Option<u32>,
    screen_height: Option<u32>,
    color_mode: Option<ColorArg>,
    detection_mode: Option<DetectionMode>,
) -> Result<()> {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let Some(pdf_path) = pdf_path else {
        if project.is_some()
            || out.is_some()
            || pages.is_some()
            || dpi.is_some()
            || target_width.is_some()
            || screen_height.is_some()
            || color_mode.is_some()
            || detection_mode.is_some()
        {
            bail!("the source is required with --project, --out, --pages, --mode and render flags");
        }
        return score2ebook_ui::launcher::Launcher::new(false).serve(addr);
    };

    let output = Some(out.unwrap_or_else(|| pdf_path.with_extension("epub")));
    let request = SessionRequest {
        source: pdf_path.clone(),
        pages,
        project,
        output,
        overrides: SettingsOverrides {
            dpi,
            target_width_px: target_width,
            screen_px_height: screen_height,
            color_mode: color_mode.map(Into::into),
            detection_mode,
        },
    };
    let session =
        Session::open_with_recent(request, score2ebook_core::recent::state_path())?;
    // Record the source only after the session opened, so a rejected request
    // never leaves a temporary or broken path in the recent list.
    let mut recent = score2ebook_core::recent::load();
    recent.remember(&pdf_path);
    if let Some(parent) = pdf_path.parent() {
        recent.remember_dir(parent);
    }
    let _ = recent.save();
    session.serve(addr)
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
    score2ebook_core::project::fill_metadata(&mut document, &input_path);

    let crops = render_all(&pdf, &document, &options)?;
    let language = extracted
        .as_ref()
        .map(|(_, _, project)| project.settings.language.clone())
        .unwrap_or_else(|| score2ebook_core::project::Settings::load_default().language);
    let book = build_epub(&document, &crops, &language)?;
    let recent = score2ebook_core::recent::load();
    let mut ui = recent.ui.clone();
    if ui.is_empty() {
        if let Some((_, _, project)) = &extracted {
            ui = project.ui.clone();
        }
    }
    let page = recent.last_page(&input_path);
    let preview = score2ebook_ui::Preview::new(pdf, document, book, dpi)
        .with_ui(ui)
        .with_page(page);
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    preview.serve(addr)
}

/// Extracts a `.S2E` bundle into a temp directory. The caller keeps the
/// `TempDir` alive for as long as the PDF is open, then it is removed.
fn extract_bundle(path: &Path) -> Result<(tempfile::TempDir, PathBuf, Project)> {
    let (bytes, project) = score2ebook_core::bundle::read_bundle(path)?;
    let dir = tempfile::TempDir::new().context("creating the bundle temp directory")?;
    let pdf = dir.path().join("source.pdf");
    std::fs::write(&pdf, bytes)?;
    Ok((dir, pdf, project))
}

fn is_bundle(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("s2e"))
}
