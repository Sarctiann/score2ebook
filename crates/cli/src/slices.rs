//! CLI orchestration for `s2e split` and `s2e merge`.

use std::path::PathBuf;

use anyhow::{bail, Context, Result};

use score2ebook_core::bundle::{read_bundle, read_bundle_bytes, write_bundle};
use score2ebook_core::model::ColorMode;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::detect_pages_resolved;
use score2ebook_core::project::{DetectionMode, Project, Settings, UiSettings, PROJECT_VERSION};
use score2ebook_core::selection::PageSelection;
use score2ebook_core::series::{
    merge_slices, series_id_for, sha256_hex, slice_file_name, split_project_with_names,
    MergeConflict, MergeOptions, SplitOptions,
};
use score2ebook_core::sessions::now_ms;

pub struct SplitRequest {
    pub input: PathBuf,
    pub out_dir: Option<PathBuf>,
    pub pages_per_slice: u32,
    pub count: Option<u32>,
    pub start_page: Option<u32>,
    pub previous: Option<PathBuf>,
    pub pages: Option<String>,
    pub dpi: Option<f32>,
    pub target_width: Option<u32>,
    pub screen_height: Option<u32>,
    pub color_mode: Option<ColorMode>,
    pub detection_mode: Option<DetectionMode>,
}

pub struct MergeRequest {
    pub slices: Vec<PathBuf>,
    pub out: PathBuf,
    pub on_conflict: MergeConflict,
    pub force: bool,
}

pub fn split(request: SplitRequest) -> Result<()> {
    let out_dir = request
        .out_dir
        .ok_or_else(|| anyhow::anyhow!("--out-dir is required"))?;
    if request.pages_per_slice == 0 {
        bail!("--pages-per-slice must be at least 1");
    }
    if request.count == Some(0) {
        bail!("--count must be at least 1");
    }
    if request.start_page.is_some() && request.previous.is_some() {
        bail!("--start-page cannot be combined with --previous");
    }
    let is_bundle = request
        .input
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("s2e"));
    if is_bundle && request.detection_mode.is_some() {
        bail!("--mode is not used with a .S2E bundle");
    }
    if is_bundle && request.pages.is_some() {
        bail!("--pages is not used with a .S2E bundle");
    }

    let (pdf, project, total_pages, parent_bundle) = if is_bundle {
        let (pdf, project) = read_bundle(&request.input)
            .with_context(|| format!("reading {}", request.input.display()))?;
        if let Some(series) = &project.series {
            bail!(
                "{} is already a slice of series {}; merge it into a plain project before splitting again",
                request.input.display(),
                series.id
            );
        }
        let total_pages = pdf_page_count(&pdf)?;
        let parent_bundle = file_name(&request.input);
        (pdf, project, total_pages, parent_bundle)
    } else {
        let selection = request.pages.as_deref().map(PageSelection::parse).transpose()?;
        let pdf_doc = PdfDoc::open(&request.input)
            .with_context(|| format!("opening {}", request.input.display()))?;
        let total_pages = pdf_doc.page_count()? as u32;
        let mut settings = Settings::load_default();
        if let Some(value) = request.dpi {
            settings.dpi = value;
        }
        if let Some(value) = request.target_width {
            settings.target_width_px = value;
        }
        if let Some(value) = request.screen_height {
            settings.screen_px_height = value;
        }
        if let Some(mode) = request.color_mode {
            settings.color_mode = mode;
        }
        if let Some(mode) = request.detection_mode {
            settings.detection_mode = mode;
        }
        let options = settings.to_options();
        let detected = detect_pages_resolved(&pdf_doc, &options, selection.as_ref(), &mut |_| {})?;
        settings.detection_mode = detected.mode;
        let mut document = detected.doc;
        score2ebook_core::project::fill_metadata(&mut document, &request.input);
        let project = Project {
            version: PROJECT_VERSION,
            doc: document,
            settings,
            ui: UiSettings::default(),
            series: None,
            translation: None,
        };
        let pdf = std::fs::read(&request.input)
            .with_context(|| format!("reading {}", request.input.display()))?;
        let parent_bundle = file_name(&request.input);
        (pdf, project, total_pages, parent_bundle)
    };

    if let Some(start_page) = request.start_page {
        if start_page == 0 || start_page > total_pages {
            bail!("--start-page is 1-based and must be between 1 and {total_pages}");
        }
    }
    let start_page = request.start_page.map(|page| page - 1);

    let previous = match &request.previous {
        Some(path) => {
            let (previous_pdf, previous_project) = read_bundle(path)
                .with_context(|| format!("reading --previous {}", path.display()))?;
            let Some(previous_series) = &previous_project.series else {
                bail!(
                    "--previous {} is not a slice bundle (no series metadata)",
                    path.display()
                );
            };
            let sha = sha256_hex(&pdf);
            if previous_series.source.sha256 != sha {
                bail!(
                    "--previous source PDF does not match the input (sha256 {} vs {})",
                    previous_series.source.sha256,
                    sha
                );
            }
            let expected_id = series_id_for(&sha);
            if previous_series.id != expected_id {
                bail!(
                    "--previous {} belongs to series {}, expected {}",
                    path.display(),
                    previous_series.id,
                    expected_id
                );
            }
            Some((previous_pdf, previous_project))
        }
        None => None,
    };
    let previous_name = request.previous.as_ref().and_then(|path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned)
    });

    if out_dir.exists() {
        if !out_dir.is_dir() {
            bail!("out_dir is not a directory");
        }
    } else {
        std::fs::create_dir_all(&out_dir)
            .with_context(|| format!("creating {}", out_dir.display()))?;
    }

    let options = SplitOptions {
        pages_per_slice: request.pages_per_slice,
        count: request.count,
        start_page,
        previous,
    };
    let slices = split_project_with_names(
        &pdf,
        &project,
        &options,
        Some(&parent_bundle),
        previous_name.as_deref(),
        Some(total_pages),
        now_ms(),
    )?;
    if slices.is_empty() {
        bail!("document has no pages to split");
    }

    for slice in &slices {
        let file = slice_file_name(&parent_bundle, slice.series.index);
        let path = out_dir.join(file);
        write_bundle(&path, &pdf, &slice.project)
            .with_context(|| format!("writing {}", path.display()))?;
        let total = slice
            .series
            .total
            .map_or_else(|| "?".to_owned(), |total| total.to_string());
        println!(
            "wrote {} (slice {}/{total}, pages {}-{})",
            path.display(),
            slice.series.index,
            slice.series.first_page + 1,
            slice.series.last_page + 1
        );
        if let Some(trailing) = &slice.series.trailing_section {
            if trailing.incomplete {
                let title = trailing.title.as_deref().unwrap_or("");
                println!(
                    "note: slice {} ends inside section \"{title}\" starting at page {}; next slice starts there",
                    slice.series.index,
                    trailing.page + 1
                );
            }
        }
    }
    Ok(())
}

pub fn merge(request: MergeRequest) -> Result<()> {
    let valid_extension = request
        .out
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("s2e"));
    if !valid_extension {
        bail!("--out must end in .s2e");
    }
    if request.slices.is_empty() {
        bail!("at least one slice is required");
    }

    let mut inputs = Vec::with_capacity(request.slices.len());
    let mut files = Vec::with_capacity(request.slices.len());
    for path in &request.slices {
        let bytes = std::fs::read(path)
            .with_context(|| format!("reading {}", path.display()))?;
        let (pdf, project) = read_bundle_bytes(&bytes)
            .with_context(|| format!("reading {}", path.display()))?;
        inputs.push((pdf, project));
        files.push(path.display().to_string());
    }
    let options = MergeOptions {
        force: request.force,
        on_conflict: request.on_conflict,
    };
    let outcome = match merge_slices(inputs, &files, &options, now_ms()) {
        Ok(outcome) => outcome,
        Err(error) => {
            let message = format!("{error:#}");
            let lines: Vec<&str> = message.lines().collect();
            if lines.iter().any(|line| line.starts_with("warning:")) {
                let mut errors = Vec::new();
                for line in lines {
                    if line.starts_with("warning:") {
                        eprintln!("{line}");
                    } else {
                        errors.push(line);
                    }
                }
                if errors.len() == 1 {
                    bail!("{}", errors[0]);
                }
                bail!("{}", errors.join("\n"));
            }
            return Err(error);
        }
    };
    for warning in &outcome.warnings {
        eprintln!("{warning}");
    }
    write_bundle(&request.out, &outcome.pdf, &outcome.project)
        .with_context(|| format!("writing {}", request.out.display()))?;
    println!(
        "merged {} slices into {} ({} pages)",
        request.slices.len(),
        request.out.display(),
        outcome.project.doc.pages.len()
    );
    Ok(())
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| "source.pdf".to_owned())
}

fn pdf_page_count(pdf: &[u8]) -> Result<u32> {
    let file = tempfile::NamedTempFile::new().context("creating a temporary PDF")?;
    std::fs::write(file.path(), pdf).context("writing the temporary PDF")?;
    let doc = PdfDoc::open(file.path())?;
    Ok(doc.page_count()? as u32)
}
