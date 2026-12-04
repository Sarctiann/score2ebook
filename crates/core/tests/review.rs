use score2ebook_core::model::{FindingKind, Page, PageKind, Rect, ReviewStatus, Staff, System};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_core::review::attach_invariants;
use score2ebook_testkit::{build_fixture, FixtureKind};

fn system(angle: f32) -> System {
    System {
        rect: Rect::new(40.0, 300.0, 440.0, 328.0),
        staves: vec![Staff {
            ys: [300.0, 307.0, 314.0, 321.0, 328.0],
            x0: 40.0,
            x1: 440.0,
        }],
        angle_deg: angle,
    }
}

fn page(systems: Vec<System>, regions: Vec<score2ebook_core::model::Region>) -> Page {
    Page {
        index: 0,
        size: (595.0, 842.0),
        kind: PageKind::Vector,
        columns: Vec::new(),
        text: Vec::new(),
        systems,
        regions,
        absorbed_blocks: 0,
        absorbed: Vec::new(),
        skew_deg: 0.0,
        findings: Vec::new(),
        review: ReviewStatus::Pending,
        flow: None,
    }
}

#[test]
fn a_system_that_lost_its_regions_is_a_finding() {
    let mut p = page(vec![system(0.0)], Vec::new());
    attach_invariants(std::slice::from_mut(&mut p));
    assert_eq!(p.findings.len(), 1, "{:?}", p.findings);
    assert_eq!(p.findings[0].kind, FindingKind::ZeroRegions);
}

#[test]
fn a_skewed_system_is_a_finding() {
    let mut p = page(vec![system(2.5)], Vec::new());
    attach_invariants(std::slice::from_mut(&mut p));
    assert!(p
        .findings
        .iter()
        .any(|f| f.kind == FindingKind::AngleSpread));
}

#[test]
fn a_page_without_systems_or_regions_has_no_findings() {
    let mut p = page(Vec::new(), Vec::new());
    attach_invariants(std::slice::from_mut(&mut p));
    assert!(p.findings.is_empty());
}

fn detected(kind: FixtureKind) -> (tempfile::TempDir, score2ebook_core::model::Document) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(kind);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    (dir, doc)
}

fn kinds(page: &Page) -> Vec<FindingKind> {
    page.findings.iter().map(|f| f.kind).collect()
}

#[test]
fn image_rects_are_top_left_page_points() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(FixtureKind::FullPagePhoto);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let rects = pdf.page(0).unwrap().image_rects().unwrap();
    assert_eq!(rects.len(), 1, "{rects:?}");
    let rect = rects[0].rect;
    assert!((rect.x0 - 100.0).abs() < 1.0, "{rect:?}");
    assert!((rect.y0 - 122.0).abs() < 1.0, "{rect:?}");
    assert!((rect.x1 - 500.0).abs() < 1.0, "{rect:?}");
    assert!((rect.y1 - 622.0).abs() < 1.0, "{rect:?}");
}

#[test]
fn drawing_groups_keep_one_entry_per_path() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(FixtureKind::VectorDiagram);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let groups = pdf.page(0).unwrap().drawing_groups().unwrap();
    assert!(groups.len() >= 8, "{groups:?}");
    assert!(groups.iter().any(|g| g.rect.width() > 300.0));
}

#[test]
fn a_photo_page_is_a_figure_finding() {
    let (_dir, doc) = detected(FixtureKind::FullPagePhoto);
    assert!(kinds(&doc.pages[0]).contains(&FindingKind::PossibleFigure));
}

#[test]
fn a_vector_diagram_is_a_figure_finding() {
    let (_dir, doc) = detected(FixtureKind::VectorDiagram);
    assert!(kinds(&doc.pages[0]).contains(&FindingKind::PossibleFigure));
}

#[test]
fn prose_scores_two_columns_and_rules_are_not_figure_findings() {
    for kind in [
        FixtureKind::ProseOnly,
        FixtureKind::PianoSystem,
        FixtureKind::TwoColumn,
        FixtureKind::Rule,
    ] {
        let (_dir, doc) = detected(kind);
        assert!(
            !kinds(&doc.pages[0]).contains(&FindingKind::PossibleFigure),
            "{kind:?} produced {:?}",
            doc.pages[0].findings
        );
    }
}

#[test]
fn a_panel_with_a_long_list_is_not_a_figure() {
    let (_dir, doc) = detected(FixtureKind::FigurePanel);
    assert!(!kinds(&doc.pages[0]).contains(&FindingKind::PossibleFigure));
}

#[test]
fn a_background_photo_under_a_long_prose_flow_is_not_a_figure() {
    let (_dir, doc) = detected(FixtureKind::ProsePhoto);
    assert!(!kinds(&doc.pages[0]).contains(&FindingKind::PossibleFigure));
}

#[test]
fn a_photo_over_the_staves_is_not_a_figure() {
    let (_dir, doc) = detected(FixtureKind::PhotoOnStaves);
    assert!(!kinds(&doc.pages[0]).contains(&FindingKind::PossibleFigure));
}

use score2ebook_core::model::{BlockKind, TextBlock};
use score2ebook_core::raster::Raster;

fn raster_with_drop_cap(with_glyph: bool) -> Raster {
    let mut raster = Raster {
        width: 400,
        height: 200,
        data: vec![255; 400 * 200],
        dpi: 72.0,
        scale: 1.0,
        ink_threshold: 160,
    };
    let mut ink = |x0: u32, y0: u32, x1: u32, y1: u32| {
        for y in y0..y1 {
            for x in x0..x1 {
                raster.data[(y * raster.width + x) as usize] = 0;
            }
        }
    };
    if with_glyph {
        ink(20, 90, 85, 130);
    }
    for n in 0..8 {
        ink(100 + n * 20, 100, 108 + n * 20, 110);
    }
    raster
}

fn lowercase_page() -> Page {
    let mut p = page(Vec::new(), Vec::new());
    p.kind = PageKind::Scanned;
    p.text = vec![TextBlock {
        id: 0,
        rect: Rect::new(100.0, 100.0, 300.0, 120.0),
        text: "e tenido una idea".to_owned(),
        kind: BlockKind::Prose,
    }];
    p
}

#[test]
fn a_tall_glyph_left_of_a_lowercase_block_is_a_drop_cap_finding() {
    let mut p = lowercase_page();
    score2ebook_core::review::attach_drop_cap(&mut p, &raster_with_drop_cap(true));
    assert!(p
        .findings
        .iter()
        .any(|f| f.kind == FindingKind::MissingDropCap));
}

#[test]
fn no_glyph_or_an_uppercase_start_is_not_a_drop_cap() {
    let mut p = lowercase_page();
    score2ebook_core::review::attach_drop_cap(&mut p, &raster_with_drop_cap(false));
    assert!(p.findings.is_empty(), "{:?}", p.findings);

    let mut upper = lowercase_page();
    upper.text[0].text = "E tenido una idea".to_owned();
    score2ebook_core::review::attach_drop_cap(&mut upper, &raster_with_drop_cap(true));
    assert!(upper.findings.is_empty(), "{:?}", upper.findings);
}

#[test]
fn a_full_page_figure_is_not_an_aspect_outlier() {
    use score2ebook_core::model::{Region, RegionKind, RegionSource};

    let mut p = page(
        Vec::new(),
        vec![Region {
            id: 1,
            kind: RegionKind::Figure,
            rect: Rect::new(0.0, 0.0, 595.0, 842.0),
            system_ids: Vec::new(),
            caption: None,
            source: RegionSource::Auto,
        }],
    );
    attach_invariants(std::slice::from_mut(&mut p));
    assert!(p.findings.is_empty(), "{:?}", p.findings);
}
