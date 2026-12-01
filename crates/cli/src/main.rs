use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use score2ebook_core::cbz::write_cbz;
use score2ebook_core::epub::write_epub;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{build_epub, cbz_pages, detect, render_all, Options};
use score2ebook_core::project::{Project, PROJECT_VERSION};
use score2ebook_core::report;

#[derive(Parser)]
#[command(name = "score2ebook", version, about = "Music-theory PDF to reflowable EPUB")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Convert a PDF into EPUB 3 and/or CBZ.
    Convert {
        pdf: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(long, value_enum, default_value_t = Format::Epub)]
        format: Format,
        #[arg(long, default_value_t = 300.0)]
        dpi: f32,
        #[arg(long)]
        project: Option<PathBuf>,
        /// Reuse the decisions saved in --project instead of detecting again.
        #[arg(long)]
        reuse: bool,
        #[arg(long)]
        report: Option<PathBuf>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum Format {
    Epub,
    Cbz,
    Both,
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
            project,
            reuse,
            report: report_path,
        } => convert(pdf, out, format, dpi, project, reuse, report_path),
    }
}

fn convert(
    pdf_path: PathBuf,
    out: PathBuf,
    format: Format,
    dpi: f32,
    project_path: Option<PathBuf>,
    reuse: bool,
    report_path: Option<PathBuf>,
) -> Result<()> {
    let doc = PdfDoc::open(&pdf_path)?;
    let options = Options {
        dpi,
        ..Options::default()
    };

    let mut document = match (&project_path, reuse) {
        (Some(path), true) if path.exists() => Project::load(path)?.doc,
        _ => detect(&doc, &options)?,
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

    let crops = render_all(&doc, &document, &options)?;

    if matches!(format, Format::Epub | Format::Both) {
        let book = build_epub(&document, &crops)?;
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
        }
        .save(&path)?;
    }

    if let Some(path) = report_path {
        let summary = report::summary(&document);
        std::fs::write(&path, serde_json::to_string_pretty(&summary)?)
            .with_context(|| format!("writing {}", path.display()))?;
    }

    Ok(())
}
