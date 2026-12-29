//! Synthetic PDF fixtures shared by every crate's tests.
//!
//! Tests must never quote the user's books, so every fixture is generated here
//! from deterministic geometry: A4 pages, a base-14 font and 1 pt rules.

use anyhow::{Context, Result};
use mupdf::document::Location;
use mupdf::link::LinkDestination;
use mupdf::pdf::{InsertFontOptions, InsertImageOptions, PageImageSource, PdfDocument};
use mupdf::{Colorspace, DestinationKind, Matrix, Outline, Pixmap, Size};
use tempfile::NamedTempFile;

const PAGE_HEIGHT: f32 = 842.0;
/// Realistic staff line spacing. At 200 dpi this is ~19 px, inside the
/// detector's accepted window.
const STAFF_SPACE: f32 = 7.0;

const COLUMN_LEFT: f32 = 40.0;
const COLUMN_RIGHT: f32 = 555.0;

const FILLER: &str =
    "musica teoria armonia escalas acordes intervalos cadencia modulacion ritmo compas";
const SHORT_FILLER: &str = "musica teoria armonia escalas acordes";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixtureKind {
    /// Three prose lines, one of them a caption, plus the column rule.
    ProseOnly,
    /// One staff with prose beside it, on the same band: a side note.
    StaffWithSideNote,
    /// One staff with analysis labels below it, then a prose line: the labels
    /// belong to the image, the prose does not.
    WithAnalysisBelow,
    /// Two staves 120 pt apart: too far to merge, close enough to share a column.
    TwoStaves,
    /// Two separate systems 62 pt apart: their crop caps would overlap.
    CloselyStackedStaves,
    /// Two staves 120 pt apart joined by a barline through the gap.
    TwoStavesJoinedByBar,
    /// Two staves whose x ranges barely overlap, with a barline only under the
    /// lower one: it must not join them.
    TwoStavesBarOutsideOverlap,
    /// A solid red rectangle a crop can colour-check.
    ColorPatch,
    /// A single page-wide horizontal rule and nothing else.
    Rule,
    /// Two columns split by a 25 pt gutter.
    TwoColumn,
    /// Prose column plus a 140 pt five-line staff fragment.
    Pickup,
    /// Treble + bass, 32 pt apart: one bracketed piano system.
    PianoSystem,
    /// Two-column page with one staff running across the gutter.
    GutterStaff,
    /// One staff with a "G-7" chord symbol 14 pt above the top line.
    WithChords,
    /// One staff with a lyric line 12 pt below the bottom line.
    WithLyrics,
    /// Chord symbol plus prose well above the system.
    WithChordsAndProse,
    /// Chord symbol plus an "Ejemplo 3-31" caption 20 pt above the top line.
    WithCaption,
    /// Body prose that cites "ejemplo 3-31", with that captioned system below.
    ExampleCiting,
    /// Two staves with a prose paragraph between them.
    StavesWithProseBetween,
    /// A full-width staff and a 140 pt pickup in the same column.
    PickupAndStaff,
    /// A letter-spaced running header, a larger letter-spaced chapter title and
    /// body prose.
    ChapterPage,
    /// A large mid-grey block with a caption below it: a full-width photo page.
    FullPagePhoto,
    /// Line-drawn boxes with chord labels inside, prose above and below.
    VectorDiagram,
    /// A book diagram with internal labels, prose above and below, and a caption.
    BookDiagram,
    /// A boxed panel full of list text: must not be a figure finding.
    FigurePanel,
    /// A near-full-page photo with a long prose flow on top: a background.
    ProsePhoto,
    /// A photo painted over two staves: its score overlap must win.
    PhotoOnStaves,
    /// A prose page with a monospace code listing and a ruled table: no staves.
    BookProse,
    /// A full staff with barline evidence, plus prose: a music page.
    MusicStaves,
}

impl FixtureKind {
    /// Every fixture that needs no external tool. The scanned builders are
    /// excluded: their output depends on Tesseract and its traineddata.
    pub const ALL: &'static [FixtureKind] = &[
        FixtureKind::ProseOnly,
        FixtureKind::StaffWithSideNote,
        FixtureKind::WithAnalysisBelow,
        FixtureKind::TwoStaves,
        FixtureKind::CloselyStackedStaves,
        FixtureKind::TwoStavesJoinedByBar,
        FixtureKind::TwoStavesBarOutsideOverlap,
        FixtureKind::ColorPatch,
        FixtureKind::Rule,
        FixtureKind::TwoColumn,
        FixtureKind::Pickup,
        FixtureKind::PianoSystem,
        FixtureKind::GutterStaff,
        FixtureKind::WithChords,
        FixtureKind::WithLyrics,
        FixtureKind::WithChordsAndProse,
        FixtureKind::WithCaption,
        FixtureKind::ExampleCiting,
        FixtureKind::StavesWithProseBetween,
        FixtureKind::PickupAndStaff,
        FixtureKind::ChapterPage,
        FixtureKind::FullPagePhoto,
        FixtureKind::VectorDiagram,
        FixtureKind::BookDiagram,
        FixtureKind::FigurePanel,
        FixtureKind::ProsePhoto,
        FixtureKind::PhotoOnStaves,
        FixtureKind::BookProse,
        FixtureKind::MusicStaves,
    ];
}

/// Writes the fixture to a temporary file that is deleted when dropped.
pub fn build_fixture(kind: FixtureKind) -> NamedTempFile {
    build(kind).expect("synthetic fixture should build")
}

/// One styled text run on a synthetic book page. `y` is the baseline distance
/// from the top edge, matching the fixtures above. `font` is a base-14 alias:
/// `helv` regular, `hebo` bold, `cour` monospace, `cobo` bold monospace.
#[derive(Debug, Clone)]
pub struct StyledRun {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub font: &'static str,
}

impl StyledRun {
    pub fn new(text: &str, x: f32, y: f32, size: f32, font: &'static str) -> Self {
        Self {
            text: text.to_owned(),
            x,
            y,
            size,
            font,
        }
    }
}

/// A one-page synthetic PDF from styled runs, for book-mode tests that need
/// font weight, size or monospace metadata.
pub fn build_styled_fixture(runs: &[StyledRun]) -> NamedTempFile {
    build_styled_pages(&[runs.to_vec()]).expect("synthetic styled fixture should build")
}

/// A multi-page synthetic PDF from styled runs, one page per slice.
pub fn build_styled_pages(pages: &[Vec<StyledRun>]) -> Result<NamedTempFile> {
    let mut doc = PdfDocument::new();
    for runs in pages {
        let mut page = doc.new_page(Size::A4)?;
        let mut fonts: Vec<(&'static str, String)> = Vec::new();
        let mut content = String::new();
        for run in runs {
            let font = match fonts.iter().find(|(alias, _)| *alias == run.font) {
                Some((_, font)) => font.clone(),
                None => {
                    let (font, _, _) =
                        page.insert_font(&mut doc, &InsertFontOptions::new(run.font))?;
                    fonts.push((run.font, font.clone()));
                    font
                }
            };
            let y = PAGE_HEIGHT - run.y;
            content.push_str(&format!(
                "BT {font} {} Tf 1 0 0 1 {} {y} Tm ({}) Tj ET\n",
                run.size,
                run.x,
                escape(&run.text)
            ));
        }
        page.insert_contents(&mut doc, content.as_bytes(), true)?;
    }

    let file = NamedTempFile::new()?;
    let path = file.path().to_str().context("temp path is not utf-8")?;
    doc.save(path)?;
    Ok(file)
}

/// A one-page PDF whose only content is a 150 dpi raster image of a title,
/// prose and a staff: a synthetic scanned page.
pub fn build_scanned_fixture() -> NamedTempFile {
    build_scanned(false).expect("synthetic scan should build")
}

/// A scanned page with a red patch over the staff: a colour scan.
pub fn build_colour_scan_fixture() -> NamedTempFile {
    build_colour_scan().expect("synthetic colour scan should build")
}

/// Three pages with a nested PDF outline.
pub fn build_outline_fixture() -> NamedTempFile {
    build_outline().expect("synthetic outline should build")
}

/// The same scanned page with a blank image: a cover or an empty leaf.
pub fn build_blank_scanned_fixture() -> NamedTempFile {
    build_scanned(true).expect("synthetic blank scan should build")
}

/// A scanned page whose whole content is rotated by `degrees` (positive
/// descends to the right), the way a crooked scan looks.
pub fn build_skewed_scan_fixture(degrees: f32) -> NamedTempFile {
    build_skewed(degrees).expect("synthetic skewed scan should build")
}

/// A scanned page whose prose is straight and whose staff is tilted by
/// `degrees`: the page-level deskew leaves it crooked, so only the per-crop
/// rotation can level it.
pub fn build_tilted_staff_scan_fixture(degrees: f32) -> NamedTempFile {
    build_tilted_staff_scan(degrees).expect("synthetic tilted staff should build")
}

fn build_tilted_staff_scan(degrees: f32) -> Result<NamedTempFile> {
    let mut source = PdfDocument::new();
    let mut page = source.new_page(Size::A4)?;
    let (font, _, _) = page.insert_font(&mut source, &InsertFontOptions::new("helv"))?;

    let mut content = String::new();
    // Enough straight prose to win the page-level skew estimate.
    for line in 0..14 {
        text_sized(&mut content, &font, 40.0, 90.0 + line as f32 * 14.0, 11.0, FILLER);
    }
    tilted_staff(&mut content, 40.0, 440.0, 420.0, degrees);
    page.insert_contents(&mut source, content.as_bytes(), true)?;

    let scale = 200.0 / 72.0;
    let pixmap = page.to_pixmap(
        &Matrix::new(scale, 0.0, 0.0, scale, 0.0, 0.0),
        &Colorspace::device_gray(),
        false,
        false,
    )?;

    let mut scanned = PdfDocument::new();
    let mut scan_page = scanned.new_page(Size::A4)?;
    scan_page.insert_image(
        &mut scanned,
        mupdf::Rect::new(0.0, 0.0, 595.0, 842.0),
        PageImageSource::Pixmap(&pixmap),
        InsertImageOptions::default(),
    )?;

    let file = NamedTempFile::new()?;
    let path = file.path().to_str().context("temp path is not utf-8")?;
    scanned.save(path)?;
    Ok(file)
}

fn tilted_staff(content: &mut String, x0: f32, x1: f32, y_top: f32, degrees: f32) {
    let slope = degrees.to_radians().tan();
    content.push_str("q 1 w 0 J 0 j\n");
    for line in 0..5 {
        let base = y_top + line as f32 * STAFF_SPACE;
        let y = |x: f32| PAGE_HEIGHT - (base + (x - x0) * slope) - 1.0;
        content.push_str(&format!("{x0} {} m {x1} {} l S\n", y(x0), y(x1)));
    }
    content.push_str("Q\n");
    // Barlines give the synthetic staff its musical evidence.
    for fraction in [0.15_f32, 0.35, 0.65, 0.85] {
        let x = x0 + (x1 - x0) * fraction;
        let line_y = |base: f32| PAGE_HEIGHT - (base + (x - x0) * slope) - 1.0;
        let top = line_y(y_top);
        let bottom = line_y(y_top + 4.0 * STAFF_SPACE);
        content.push_str(&format!("{x} {top} m {x} {bottom} l S\n"));
    }
}

fn build_skewed(degrees: f32) -> Result<NamedTempFile> {
    let mut source = PdfDocument::new();
    let mut page = source.new_page(Size::A4)?;
    let (font, _, _) = page.insert_font(&mut source, &InsertFontOptions::new("helv"))?;
    let (title_font, _, _) = page.insert_font(&mut source, &InsertFontOptions::new("cour"))?;

    let mut content = String::new();
    spaced_text(&mut content, &title_font, 40.0, 40.0, 20.0, "CAPITULO UNO");
    text_sized(&mut content, &font, 40.0, 100.0, 11.0, FILLER);
    text_sized(&mut content, &font, 40.0, 120.0, 11.0, SHORT_FILLER);
    scanned_staff(&mut content, 40.0, 440.0, 300.0);
    page.insert_contents(&mut source, content.as_bytes(), true)?;

    let scale = 200.0 / 72.0;
    let (sin, cos) = degrees.to_radians().sin_cos();
    let (width_pt, height_pt) = (595.0, 842.0);
    let (cx, cy) = (width_pt / 2.0, height_pt / 2.0);
    let matrix = Matrix::new(
        scale * cos,
        scale * sin,
        -scale * sin,
        scale * cos,
        scale * (cx - (cos * cx - sin * cy)),
        scale * (cy - (sin * cx + cos * cy)),
    );
    let pixmap = page.to_pixmap(&matrix, &Colorspace::device_gray(), false, false)?;

    let page_w = pixmap.width() as f32 / scale;
    let page_h = pixmap.height() as f32 / scale;
    let mut scanned = PdfDocument::new();
    let mut scan_page = scanned.new_page(Size::new(page_w, page_h))?;
    scan_page.insert_image(
        &mut scanned,
        mupdf::Rect::new(0.0, 0.0, page_w, page_h),
        PageImageSource::Pixmap(&pixmap),
        InsertImageOptions::default(),
    )?;

    let file = NamedTempFile::new()?;
    let path = file.path().to_str().context("temp path is not utf-8")?;
    scanned.save(path)?;
    Ok(file)
}

/// Whether Tesseract has the Spanish traineddata installed.
pub fn tesseract_has_spanish() -> bool {
    std::process::Command::new("tesseract")
        .arg("--list-langs")
        .output()
        .map(|output| {
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .any(|line| line.trim() == "spa")
        })
        .unwrap_or(false)
}

fn build_colour_scan() -> Result<NamedTempFile> {
    let mut source = PdfDocument::new();
    let mut page = source.new_page(Size::A4)?;
    let (font, _, _) = page.insert_font(&mut source, &InsertFontOptions::new("helv"))?;
    let (title_font, _, _) = page.insert_font(&mut source, &InsertFontOptions::new("cour"))?;

    let mut content = String::new();
    spaced_text(&mut content, &title_font, 40.0, 40.0, 20.0, "CAPITULO UNO");
    text_sized(&mut content, &font, 40.0, 100.0, 11.0, FILLER);
    scanned_staff(&mut content, 40.0, 440.0, 300.0);
    // A red patch over the staff, so a crop must keep it red.
    content.push_str("1 0 0 rg 60 520 120 60 re f\n");
    page.insert_contents(&mut source, content.as_bytes(), true)?;

    let scale = 200.0 / 72.0;
    let pixmap = page.to_pixmap(
        &Matrix::new(scale, 0.0, 0.0, scale, 0.0, 0.0),
        &Colorspace::device_rgb(),
        false,
        false,
    )?;

    let mut scanned = PdfDocument::new();
    let mut scan_page = scanned.new_page(Size::A4)?;
    scan_page.insert_image(
        &mut scanned,
        mupdf::Rect::new(0.0, 0.0, 595.0, 842.0),
        PageImageSource::Pixmap(&pixmap),
        InsertImageOptions::default(),
    )?;

    let file = NamedTempFile::new()?;
    let path = file.path().to_str().context("temp path is not utf-8")?;
    scanned.save(path)?;
    Ok(file)
}

fn build_scanned(blank: bool) -> Result<NamedTempFile> {
    let mut source = PdfDocument::new();
    let mut page = source.new_page(Size::A4)?;
    let (font, _, _) = page.insert_font(&mut source, &InsertFontOptions::new("helv"))?;
    let (title_font, _, _) = page.insert_font(&mut source, &InsertFontOptions::new("cour"))?;

    let mut content = String::new();
    if !blank {
        spaced_text(&mut content, &title_font, 40.0, 40.0, 20.0, "CAPITULO UNO");
        text_sized(&mut content, &font, 40.0, 100.0, 11.0, FILLER);
        text_sized(&mut content, &font, 40.0, 120.0, 11.0, SHORT_FILLER);
        scanned_staff(&mut content, 40.0, 440.0, 300.0);
    }
    page.insert_contents(&mut source, content.as_bytes(), true)?;

    // The real scan is 200 dpi; at 150 the 1.5× upscale cap would leave the
    // 400 pt staff under the 1400 px output width.
    let scale = 200.0 / 72.0;
    let pixmap = page.to_pixmap(
        &Matrix::new(scale, 0.0, 0.0, scale, 0.0, 0.0),
        &Colorspace::device_gray(),
        false,
        false,
    )?;

    let mut scanned = PdfDocument::new();
    let mut scan_page = scanned.new_page(Size::A4)?;
    scan_page.insert_image(
        &mut scanned,
        mupdf::Rect::new(0.0, 0.0, 595.0, 842.0),
        PageImageSource::Pixmap(&pixmap),
        InsertImageOptions::default(),
    )?;

    let file = NamedTempFile::new()?;
    let path = file.path().to_str().context("temp path is not utf-8")?;
    scanned.save(path)?;
    Ok(file)
}

/// A PDF with `count` vector pages, each holding one synthetic line, so tests
/// can assert which physical pages were processed.
pub fn build_pages(count: usize) -> NamedTempFile {
    build_pages_inner(count).expect("synthetic fixture should build")
}

fn build_pages_inner(count: usize) -> Result<NamedTempFile> {
    let mut doc = PdfDocument::new();
    for n in 0..count {
        let mut page = doc.new_page(Size::A4)?;
        let (font, _, _) = page.insert_font(&mut doc, &InsertFontOptions::new("helv"))?;
        let mut content = String::new();
        text(
            &mut content,
            &font,
            COLUMN_LEFT,
            150.0,
            &format!("pagina {}", n + 1),
        );
        page.insert_contents(&mut doc, content.as_bytes(), true)?;
    }

    let file = NamedTempFile::new()?;
    let path = file.path().to_str().context("temp path is not utf-8")?;
    doc.save(path)?;
    Ok(file)
}

/// A two-page fixture whose cover (page 0) carries a normal text line plus a
/// block of text placed entirely outside the page box (an off-page bleed /
/// duplicate layer). The cover rule must absorb that block too.
pub fn build_cover_with_bleed() -> NamedTempFile {
    build_cover_with_bleed_inner().expect("synthetic fixture should build")
}

fn build_cover_with_bleed_inner() -> Result<NamedTempFile> {
    let mut doc = PdfDocument::new();
    let mut page = doc.new_page(Size::A4)?;
    let (font, _, _) = page.insert_font(&mut doc, &InsertFontOptions::new("helv"))?;
    let mut content = String::new();
    text(&mut content, &font, COLUMN_LEFT, 150.0, "pagina 1 portada");
    text(
        &mut content,
        &font,
        -400.0,
        150.0,
        "bleed text placed outside the page box",
    );
    page.insert_contents(&mut doc, content.as_bytes(), true)?;
    let mut page = doc.new_page(Size::A4)?;
    let (font, _, _) = page.insert_font(&mut doc, &InsertFontOptions::new("helv"))?;
    let mut content = String::new();
    text(&mut content, &font, COLUMN_LEFT, 150.0, "pagina 2");
    page.insert_contents(&mut doc, content.as_bytes(), true)?;

    let file = NamedTempFile::new()?;
    let path = file.path().to_str().context("temp path is not utf-8")?;
    doc.save(path)?;
    Ok(file)
}

/// A flat grey raster used as a synthetic photo.
fn grey_pixmap(width: i32, height: i32) -> Result<Pixmap> {
    let mut pixmap = Pixmap::new_with_w_h(&Colorspace::device_gray(), width, height, false)?;
    pixmap.clear_with(140)?;
    Ok(pixmap)
}

/// A blank raster: a placement that must not hide the ink painted over it.
fn blank_pixmap(width: i32, height: i32) -> Result<Pixmap> {
    let mut pixmap = Pixmap::new_with_w_h(&Colorspace::device_gray(), width, height, false)?;
    pixmap.clear_with(255)?;
    Ok(pixmap)
}

fn build_outline() -> Result<NamedTempFile> {
    let mut doc = PdfDocument::new();
    for title in ["Part I", "Chapter One", "Chapter Two"] {
        let mut page = doc.new_page(Size::A4)?;
        let (font, _, _) = page.insert_font(&mut doc, &InsertFontOptions::new("helv"))?;
        let mut content = String::new();
        text(&mut content, &font, 40.0, 100.0, title);
        page.insert_contents(&mut doc, content.as_bytes(), true)?;
    }

    let dest = |page: u32| LinkDestination {
        loc: Location {
            chapter: 0,
            page_in_chapter: page,
            page_number: page,
        },
        kind: DestinationKind::Fit,
    };
    let part = Outline {
        title: "Part I".to_owned(),
        uri: None,
        dest: Some(dest(0)),
        down: vec![
            Outline {
                title: "Chapter One".to_owned(),
                uri: None,
                dest: Some(dest(1)),
                down: Vec::new(),
            },
            Outline {
                title: "Chapter Two".to_owned(),
                uri: None,
                dest: Some(dest(2)),
                down: Vec::new(),
            },
        ],
    };
    doc.set_outlines(&[part])?;

    let file = NamedTempFile::new()?;
    let path = file.path().to_str().context("temp path is not utf-8")?;
    doc.save(path)?;
    Ok(file)
}

fn build(kind: FixtureKind) -> Result<NamedTempFile> {
    let mut doc = PdfDocument::new();
    let mut page = doc.new_page(Size::A4)?;
    let (font, _, _) = page.insert_font(&mut doc, &InsertFontOptions::new("helv"))?;
    // Monospaced, so the synthetic letter gaps stay uniform.
    let (title_font, _, _) = page.insert_font(&mut doc, &InsertFontOptions::new("cour"))?;

    let mut content = String::new();

    match kind {
        FixtureKind::ProseOnly => {
            text(&mut content, &font, COLUMN_LEFT, 60.0, "Ejemplo 3-31");
            text(&mut content, &font, COLUMN_LEFT, 150.0, FILLER);
            text(&mut content, &font, COLUMN_LEFT, 180.0, SHORT_FILLER);
            text(&mut content, &font, COLUMN_LEFT, 210.0, FILLER);
            rule(&mut content, COLUMN_LEFT, COLUMN_RIGHT, 640.0);
        }
        FixtureKind::WithAnalysisBelow => {
            rule(&mut content, COLUMN_LEFT, COLUMN_RIGHT, 640.0);
            staff(&mut content, 40.0, 440.0, 300.0);
            text(&mut content, &font, 100.0, 380.0, "II");
            text(&mut content, &font, 100.0, 395.0, "tonalidad de D");
            text(&mut content, &font, 40.0, 430.0, FILLER);
        }
        FixtureKind::StaffWithSideNote => {
            rule(&mut content, COLUMN_LEFT, COLUMN_RIGHT, 640.0);
            staff(&mut content, 40.0, 300.0, 300.0);
            text(
                &mut content,
                &font,
                340.0,
                300.0,
                "Nota al margen del ejemplo",
            );
            text(&mut content, &font, 340.0, 340.0, "mayor");
        }
        FixtureKind::TwoStaves => {
            text(&mut content, &font, COLUMN_LEFT, 150.0, FILLER);
            text(&mut content, &font, COLUMN_LEFT, 180.0, SHORT_FILLER);
            rule(&mut content, COLUMN_LEFT, COLUMN_RIGHT, 640.0);
            staff(&mut content, 40.0, 440.0, 300.0);
            staff(&mut content, 40.0, 440.0, 420.0);
        }
        FixtureKind::CloselyStackedStaves => {
            rule(&mut content, COLUMN_LEFT, COLUMN_RIGHT, 640.0);
            staff(&mut content, 40.0, 440.0, 300.0);
            staff(&mut content, 40.0, 440.0, 390.0);
        }
        FixtureKind::TwoStavesJoinedByBar => {
            rule(&mut content, COLUMN_LEFT, COLUMN_RIGHT, 640.0);
            staff(&mut content, 40.0, 440.0, 300.0);
            staff(&mut content, 40.0, 440.0, 420.0);
            vrule(&mut content, 240.0, 300.0, 448.0);
        }
        FixtureKind::TwoStavesBarOutsideOverlap => {
            rule(&mut content, COLUMN_LEFT, COLUMN_RIGHT, 640.0);
            staff(&mut content, 40.0, 300.0, 300.0);
            staff(&mut content, 200.0, 440.0, 420.0);
            vrule(&mut content, 360.0, 328.0, 420.0);
        }
        FixtureKind::ColorPatch => {
            content.push_str("1 0 0 rg 100 700 200 100 re f\n");
        }
        FixtureKind::Rule => {
            rule(&mut content, COLUMN_LEFT, COLUMN_RIGHT, 640.0);
        }
        FixtureKind::TwoColumn => {
            for y in [150.0, 180.0, 210.0] {
                text(&mut content, &font, COLUMN_LEFT, y, SHORT_FILLER);
                text(&mut content, &font, 310.0, y, SHORT_FILLER);
            }
            rule(&mut content, COLUMN_LEFT, 285.0, 640.0);
            rule(&mut content, 310.0, COLUMN_RIGHT, 640.0);
        }
        FixtureKind::Pickup => {
            text(&mut content, &font, COLUMN_LEFT, 150.0, FILLER);
            text(&mut content, &font, COLUMN_LEFT, 180.0, SHORT_FILLER);
            rule(&mut content, COLUMN_LEFT, COLUMN_RIGHT, 640.0);
            staff(&mut content, 40.0, 180.0, 500.0);
        }
        FixtureKind::PianoSystem => {
            text(&mut content, &font, COLUMN_LEFT, 150.0, FILLER);
            rule(&mut content, COLUMN_LEFT, COLUMN_RIGHT, 640.0);
            staff(&mut content, 40.0, 440.0, 300.0);
            staff(&mut content, 40.0, 440.0, 332.0);
        }
        FixtureKind::GutterStaff => {
            for y in [150.0, 180.0, 210.0] {
                text(&mut content, &font, COLUMN_LEFT, y, SHORT_FILLER);
                text(&mut content, &font, 310.0, y, SHORT_FILLER);
            }
            rule(&mut content, COLUMN_LEFT, 285.0, 640.0);
            rule(&mut content, 310.0, COLUMN_RIGHT, 640.0);
            staff(&mut content, COLUMN_LEFT, COLUMN_RIGHT, 500.0);
        }
        FixtureKind::WithChords => {
            rule(&mut content, COLUMN_LEFT, COLUMN_RIGHT, 640.0);
            staff(&mut content, 40.0, 440.0, 320.0);
            text(&mut content, &font, 40.0, 306.0, "G-7");
        }
        FixtureKind::WithLyrics => {
            rule(&mut content, COLUMN_LEFT, COLUMN_RIGHT, 640.0);
            staff(&mut content, 40.0, 440.0, 300.0);
            text(&mut content, &font, 40.0, 340.0, "la la la");
        }
        FixtureKind::WithChordsAndProse => {
            text(&mut content, &font, COLUMN_LEFT, 200.0, FILLER);
            rule(&mut content, COLUMN_LEFT, COLUMN_RIGHT, 640.0);
            staff(&mut content, 40.0, 440.0, 320.0);
            text(&mut content, &font, 40.0, 306.0, "G-7");
        }
        FixtureKind::WithCaption => {
            rule(&mut content, COLUMN_LEFT, COLUMN_RIGHT, 640.0);
            staff(&mut content, 40.0, 440.0, 320.0);
            text(&mut content, &font, 40.0, 306.0, "G-7");
            text(&mut content, &font, 40.0, 290.0, "Ejemplo 3-31");
        }
        FixtureKind::ExampleCiting => {
            text(
                &mut content,
                &font,
                COLUMN_LEFT,
                150.0,
                "vease el ejemplo 3-31 para mas detalle",
            );
            rule(&mut content, COLUMN_LEFT, COLUMN_RIGHT, 640.0);
            staff(&mut content, 40.0, 440.0, 320.0);
            text(&mut content, &font, 40.0, 268.0, "Ejemplo 3-31");
        }
        FixtureKind::StavesWithProseBetween => {
            text(&mut content, &font, COLUMN_LEFT, 370.0, SHORT_FILLER);
            rule(&mut content, COLUMN_LEFT, COLUMN_RIGHT, 660.0);
            staff(&mut content, 40.0, 440.0, 300.0);
            staff(&mut content, 40.0, 440.0, 420.0);
        }
        FixtureKind::PickupAndStaff => {
            text(&mut content, &font, COLUMN_LEFT, 150.0, FILLER);
            rule(&mut content, COLUMN_LEFT, COLUMN_RIGHT, 660.0);
            staff(&mut content, 40.0, 440.0, 300.0);
            staff(&mut content, 40.0, 180.0, 500.0);
        }
        FixtureKind::ChapterPage => {
            spaced_text(&mut content, &title_font, 40.0, 20.0, 9.0, "CAPITULO");
            // Right-aligned, like the real chapter titles, so the running
            // header and the title do not merge into one block.
            spaced_text(&mut content, &title_font, 300.0, 40.0, 20.0, "CAPITULO UNO");
            text_sized(&mut content, &font, 40.0, 100.0, 11.0, FILLER);
            text_sized(&mut content, &font, 40.0, 120.0, 11.0, SHORT_FILLER);
        }
        FixtureKind::FullPagePhoto => {
            let pixmap = grey_pixmap(400, 500)?;
            page.insert_image(
                &mut doc,
                mupdf::Rect::new(100.0, 220.0, 500.0, 720.0),
                PageImageSource::Pixmap(&pixmap),
                InsertImageOptions::default(),
            )?;
            text(&mut content, &font, 100.0, 740.0, "Figura 1-1 Una foto");
        }
        FixtureKind::FigurePanel => {
            text(&mut content, &font, COLUMN_LEFT, 120.0, FILLER);
            for y in [200.0, 500.0] {
                rule(&mut content, 120.0, 460.0, y);
            }
            for x in [120.0, 460.0] {
                vrule(&mut content, x, 200.0, 500.0);
            }
            for n in 0..14 {
                text_sized(
                    &mut content,
                    &font,
                    130.0,
                    215.0 + n as f32 * 18.0,
                    10.0,
                    "Un tema de forma AABA de treinta y dos compases",
                );
            }
        }
        FixtureKind::ProsePhoto => {
            let pixmap = grey_pixmap(555, 740)?;
            page.insert_image(
                &mut doc,
                mupdf::Rect::new(20.0, 82.0, 575.0, 822.0),
                PageImageSource::Pixmap(&pixmap),
                InsertImageOptions::default(),
            )?;
            for n in 0..8 {
                text(&mut content, &font, 40.0, 90.0 + n as f32 * 18.0, FILLER);
            }
        }
        FixtureKind::PhotoOnStaves => {
            // Painted before the staff content, and blank, so the staves stay
            // detectable: a grey photo would hide them and the fixture would
            // pass for the wrong reason.
            let pixmap = blank_pixmap(400, 160)?;
            page.insert_image(
                &mut doc,
                mupdf::Rect::new(40.0, 402.0, 440.0, 562.0),
                PageImageSource::Pixmap(&pixmap),
                InsertImageOptions::default(),
            )?;
            staff(&mut content, 40.0, 440.0, 300.0);
            staff(&mut content, 40.0, 440.0, 420.0);
        }
        FixtureKind::BookProse => {
            text_sized(
                &mut content,
                &title_font,
                40.0,
                60.0,
                16.0,
                "Chapter 3 Overview",
            );
            for (n, line) in [
                "Prose explains how the pipeline works",
                "and how pages are classified together",
            ]
            .iter()
            .enumerate()
            {
                text_sized(
                    &mut content,
                    &font,
                    COLUMN_LEFT,
                    100.0 + n as f32 * 18.0,
                    11.0,
                    line,
                );
            }
            for (n, line) in ["if value > 0 {", "    return value + 1;", "}"]
                .iter()
                .enumerate()
            {
                text_sized(
                    &mut content,
                    &title_font,
                    COLUMN_LEFT,
                    160.0 + n as f32 * 14.0,
                    10.0,
                    line,
                );
            }
            for y in [260.0, 284.0, 308.0, 332.0, 356.0] {
                rule(&mut content, 120.0, 480.0, y);
            }
            vrule(&mut content, 120.0, 260.0, 356.0);
            vrule(&mut content, 480.0, 260.0, 356.0);
            for (n, (x, label)) in [
                (130.0, "Name"),
                (300.0, "Value"),
                (130.0, "alpha"),
                (300.0, "42"),
            ]
            .iter()
            .enumerate()
            {
                text_sized(
                    &mut content,
                    &font,
                    *x,
                    280.0 + (n / 2) as f32 * 24.0,
                    10.0,
                    label,
                );
            }
        }
        FixtureKind::MusicStaves => {
            text(&mut content, &font, COLUMN_LEFT, 100.0, FILLER);
            staff(&mut content, 40.0, 440.0, 300.0);
            text(&mut content, &font, COLUMN_LEFT, 380.0, SHORT_FILLER);
        }
        FixtureKind::VectorDiagram => {
            text(&mut content, &font, COLUMN_LEFT, 100.0, FILLER);
            // Two boxes 10 pt apart: one figure only if the pieces merge.
            for y in [180.0, 300.0, 310.0, 420.0] {
                rule(&mut content, 120.0, 470.0, y);
            }
            for x in [120.0, 470.0] {
                vrule(&mut content, x, 180.0, 300.0);
                vrule(&mut content, x, 310.0, 420.0);
            }
            for (x, y, label) in [
                (170.0, 250.0, "C"),
                (345.0, 250.0, "G"),
                (345.0, 350.0, "Bb"),
                (160.0, 350.0, "Ciclo"),
                (485.0, 250.0, "D"),
            ] {
                text_sized(&mut content, &font, x, y, 12.0, label);
            }
            text(&mut content, &font, COLUMN_LEFT, 520.0, FILLER);
        }
        FixtureKind::BookDiagram => {
            text_sized(
                &mut content,
                &font,
                COLUMN_LEFT,
                90.0,
                11.0,
                "Introductory prose before the diagram appears here",
            );
            for y in [180.0, 290.0, 300.0, 410.0] {
                rule(&mut content, 120.0, 470.0, y);
            }
            for x in [120.0, 470.0] {
                vrule(&mut content, x, 180.0, 290.0);
                vrule(&mut content, x, 300.0, 410.0);
            }
            for (x, y, label) in [
                (150.0, 240.0, "Input"),
                (330.0, 240.0, "Output"),
                (150.0, 360.0, "Buffer"),
                (330.0, 360.0, "Queue"),
            ] {
                text_sized(&mut content, &font, x, y, 11.0, label);
            }
            text_sized(
                &mut content,
                &font,
                125.0,
                442.0,
                11.0,
                "Figure 1.1 Synthetic block diagram",
            );
            text_sized(
                &mut content,
                &font,
                COLUMN_LEFT,
                500.0,
                11.0,
                "Closing prose after the diagram stays in the text flow",
            );
        }
    }

    page.insert_contents(&mut doc, content.as_bytes(), true)?;

    let file = NamedTempFile::new()?;
    let path = file.path().to_str().context("temp path is not utf-8")?;
    doc.save(path)?;
    Ok(file)
}

/// Places `label` with its baseline `y_top` points below the top edge.
fn text(content: &mut String, font: &str, x: f32, y_top: f32, label: &str) {
    text_sized(content, font, x, y_top, 11.0, label);
}

fn text_sized(content: &mut String, font: &str, x: f32, y_top: f32, size: f32, label: &str) {
    let y = PAGE_HEIGHT - y_top;
    content.push_str(&format!(
        "BT {font} {size} Tf 1 0 0 1 {x} {y} Tm ({}) Tj ET\n",
        escape(label)
    ));
}

/// Places one character at a time, with a small letter gap and a larger gap at
/// real spaces, the way the target books typeset chapter titles.
fn spaced_text(content: &mut String, font: &str, x: f32, y_top: f32, size: f32, label: &str) {
    let mut x = x;
    // Courier is 0.6 em wide; the extra 1.2 is the letter gap.
    let advance = size * 0.6 + 1.2;
    for ch in label.chars() {
        if ch == ' ' {
            x += 6.0;
            continue;
        }
        text_sized(content, font, x, y_top, size, &ch.to_string());
        x += advance;
    }
}

/// A 1 pt filled rule whose top edge sits `y_top` points below the page top.
fn rule(content: &mut String, x0: f32, x1: f32, y_top: f32) {
    let y = PAGE_HEIGHT - y_top - 1.0;
    content.push_str(&format!("{x0} {y} {} 1 re f\n", x1 - x0));
}

/// A 1 pt vertical rule from `y0_top` to `y1_top`, both measured from the page
/// top like the staff lines.
fn vrule(content: &mut String, x: f32, y0_top: f32, y1_top: f32) {
    let y = PAGE_HEIGHT - y1_top;
    content.push_str(&format!("{x} {y} 1 {} re f\n", y1_top - y0_top));
}

fn staff(content: &mut String, x0: f32, x1: f32, y_top: f32) {
    for line in 0..5 {
        rule(content, x0, x1, y_top + line as f32 * STAFF_SPACE);
    }
    // Solid notehead blobs centered on the second line are the musical
    // evidence the auto classifier looks for. Eight keep at least four in each
    // column of a gutter-spanning staff.
    for fraction in [0.15_f32, 0.25, 0.35, 0.45, 0.55, 0.65, 0.75, 0.85] {
        let x = x0 + (x1 - x0) * fraction;
        let centre = y_top + STAFF_SPACE + 0.5;
        let top = centre - 2.75;
        let bottom = PAGE_HEIGHT - (top + 5.5);
        content.push_str(&format!("{x} {bottom} 6 5.5 re f\n"));
    }
}

/// A scanned-page staff with thin barlines as its musical evidence. Raster
/// scans resample slightly, so these survive the scan without changing the
/// page skew estimate.
fn scanned_staff(content: &mut String, x0: f32, x1: f32, y_top: f32) {
    for line in 0..5 {
        rule(content, x0, x1, y_top + line as f32 * STAFF_SPACE);
    }
    for fraction in [0.15_f32, 0.35, 0.65, 0.85] {
        let x = x0 + (x1 - x0) * fraction;
        vrule(content, x, y_top, y_top + 4.0 * STAFF_SPACE);
    }
}

fn escape(label: &str) -> String {
    label
        .replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
}
