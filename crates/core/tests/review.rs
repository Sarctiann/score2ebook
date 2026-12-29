use score2ebook_core::model::Finding;
use score2ebook_core::model::{FindingKind, Page, PageKind, Rect, ReviewStatus, Staff, System};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_core::project::DetectionMode;
use score2ebook_core::review::{attach_invariants, page_severity, severity};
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
        translation: None,
        text_repair: None,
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
    let doc = detect_pages(
        &pdf,
        &Options {
            detection_mode: DetectionMode::Music,
            ..Options::default()
        },
        None,
    )
    .unwrap();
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
        translation: None,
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

/// The drop cap on a scanned page can touch the first line or the page frame,
/// so its ink component is not a compact glyph box. The detector must still
/// see the tall ink to the left of the lowercase start.
fn raster_with_merged_drop_cap() -> Raster {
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
    // A tall glyph that runs into the first letter of the line.
    ink(20, 90, 115, 140);
    for n in 0..8 {
        ink(100 + n * 20, 100, 108 + n * 20, 110);
    }
    raster
}

#[test]
fn a_drop_cap_merged_with_the_first_line_is_still_a_finding() {
    let mut p = lowercase_page();
    score2ebook_core::review::attach_drop_cap(&mut p, &raster_with_merged_drop_cap());
    assert!(
        p.findings
            .iter()
            .any(|f| f.kind == FindingKind::MissingDropCap),
        "{:?}",
        p.findings
    );
}

#[test]
fn one_drop_cap_finding_per_page() {
    let mut p = lowercase_page();
    let mut second = p.text[0].clone();
    second.rect = Rect::new(100.0, 140.0, 300.0, 160.0);
    p.text.push(second);
    score2ebook_core::review::attach_drop_cap(&mut p, &raster_with_drop_cap(true));
    let count = p
        .findings
        .iter()
        .filter(|f| f.kind == FindingKind::MissingDropCap)
        .count();
    assert_eq!(count, 1, "{:?}", p.findings);
}

#[test]
fn a_tiny_mark_is_not_a_drop_cap() {
    let mut raster = Raster {
        width: 400,
        height: 200,
        data: vec![255; 400 * 200],
        dpi: 72.0,
        scale: 1.0,
        ink_threshold: 160,
    };
    for x in 20..85 {
        for y in 100..103 {
            raster.data[(y * raster.width + x) as usize] = 0;
        }
    }
    for n in 0..8 {
        for y in 100..110 {
            for x in 100 + n * 20..108 + n * 20 {
                raster.data[(y * raster.width + x) as usize] = 0;
            }
        }
    }
    let mut p = lowercase_page();
    score2ebook_core::review::attach_drop_cap(&mut p, &raster);
    assert!(p.findings.is_empty(), "{:?}", p.findings);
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
            angle_deg: None,
            math: None,
        }],
    );
    attach_invariants(std::slice::from_mut(&mut p));
    assert!(p.findings.is_empty(), "{:?}", p.findings);
}

#[test]
fn a_narrow_single_staff_example_is_not_an_aspect_outlier() {
    use score2ebook_core::model::{Region, RegionKind, RegionSource};

    let mut p = page(
        Vec::new(),
        vec![Region {
            id: 1,
            kind: RegionKind::Score,
            rect: Rect::new(54.0, 383.0, 195.0, 513.0),
            system_ids: vec![0],
            caption: None,
            source: RegionSource::Auto,
            angle_deg: None,
            math: None,
        }],
    );
    attach_invariants(std::slice::from_mut(&mut p));
    assert!(p.findings.is_empty(), "{:?}", p.findings);
}

#[test]
fn a_chord_label_outside_every_region_is_a_finding() {
    use score2ebook_core::model::{Region, RegionKind, RegionSource};

    let mut p = page(
        Vec::new(),
        vec![Region {
            id: 1,
            kind: RegionKind::Score,
            rect: Rect::new(40.0, 40.0, 300.0, 100.0),
            system_ids: vec![0],
            caption: None,
            source: RegionSource::Auto,
            angle_deg: None,
            math: None,
        }],
    );
    p.text = vec![TextBlock {
        id: 0,
        rect: Rect::new(320.0, 130.0, 380.0, 140.0),
        text: "G7b9".to_owned(),
        kind: BlockKind::Prose,
        translation: None,
    }];
    attach_invariants(std::slice::from_mut(&mut p));
    assert!(p
        .findings
        .iter()
        .any(|finding| finding.kind == FindingKind::NotationOutsideRegion));
}

#[test]
fn a_separate_sentence_with_a_chord_is_not_a_notation_label() {
    use score2ebook_core::model::{Region, RegionKind, RegionSource};

    let mut p = page(
        Vec::new(),
        vec![Region {
            id: 1,
            kind: RegionKind::Score,
            rect: Rect::new(40.0, 40.0, 300.0, 100.0),
            system_ids: vec![0],
            caption: None,
            source: RegionSource::Auto,
            angle_deg: None,
            math: None,
        }],
    );
    p.text = vec![TextBlock {
        id: 0,
        rect: Rect::new(320.0, 130.0, 500.0, 140.0),
        text: "El acorde de G7b9 suena así".to_owned(),
        kind: BlockKind::Prose,
        translation: None,
    }];
    attach_invariants(std::slice::from_mut(&mut p));
    assert!(!p
        .findings
        .iter()
        .any(|finding| finding.kind == FindingKind::NotationOutsideRegion));
}

#[test]
fn a_dropped_scanned_image_is_a_finding() {
    let mut p = page(Vec::new(), Vec::new());
    p.index = 1;
    p.kind = PageKind::Scanned;
    attach_invariants(std::slice::from_mut(&mut p));
    assert!(p
        .findings
        .iter()
        .any(|finding| finding.kind == FindingKind::PageImageDropped));
}

#[test]
fn a_reading_order_that_returns_to_an_earlier_column_is_a_finding() {
    let mut p = page(Vec::new(), Vec::new());
    p.columns = vec![
        Rect::new(0.0, 0.0, 300.0, 842.0),
        Rect::new(300.0, 0.0, 595.0, 842.0),
    ];
    p.text = vec![
        TextBlock {
            id: 0,
            rect: Rect::new(350.0, 100.0, 450.0, 112.0),
            text: "derecha".to_owned(),
            kind: BlockKind::Prose,
            translation: None,
        },
        TextBlock {
            id: 1,
            rect: Rect::new(50.0, 200.0, 150.0, 212.0),
            text: "izquierda".to_owned(),
            kind: BlockKind::Prose,
            translation: None,
        },
    ];
    attach_invariants(std::slice::from_mut(&mut p));
    assert!(p
        .findings
        .iter()
        .any(|finding| finding.kind == FindingKind::ScrambledReadingOrder));
}

#[test]
fn page_layouts_are_image_text_and_mixed() {
    use score2ebook_core::model::{PageLayout, Region, RegionKind, RegionSource};

    let mut cover = page(
        Vec::new(),
        vec![Region {
            id: 1,
            kind: RegionKind::Figure,
            rect: Rect::new(0.0, 0.0, 595.0, 842.0),
            system_ids: Vec::new(),
            caption: None,
            source: RegionSource::Auto,
            angle_deg: None,
            math: None,
        }],
    );
    assert_eq!(score2ebook_core::review::layout(&cover), PageLayout::Image);

    let mut text = page(Vec::new(), Vec::new());
    text.text = vec![TextBlock {
        id: 0,
        rect: Rect::new(40.0, 100.0, 300.0, 112.0),
        text: "texto".to_owned(),
        kind: BlockKind::Prose,
        translation: None,
    }];
    assert_eq!(score2ebook_core::review::layout(&text), PageLayout::Text);

    cover.regions[0].kind = RegionKind::Score;
    cover.text = text.text.clone();
    assert_eq!(score2ebook_core::review::layout(&cover), PageLayout::Mixed);
}

fn finding(kind: FindingKind) -> Finding {
    Finding {
        kind,
        detail: String::new(),
    }
}

#[test]
fn severity_ranks_lost_content_above_crop_boundaries_above_doubts() {
    for kind in [
        FindingKind::ZeroRegions,
        FindingKind::PageImageDropped,
        FindingKind::NotationOutsideRegion,
        FindingKind::ScrambledReadingOrder,
        FindingKind::IllegibleText,
    ] {
        assert_eq!(severity(kind), 3, "{kind:?} loses content");
    }
    for kind in [
        FindingKind::TextInsideRegion,
        FindingKind::RegionClipsBlock,
        FindingKind::RegionAspectOutlier,
    ] {
        assert_eq!(severity(kind), 2, "{kind:?} is a crop boundary");
    }
    for kind in [
        FindingKind::PossibleFigure,
        FindingKind::AngleSpread,
        FindingKind::MissingDropCap,
    ] {
        assert_eq!(severity(kind), 1, "{kind:?} is a doubt");
    }
}

#[test]
fn a_page_takes_the_severity_of_its_worst_finding() {
    let mut p = page(Vec::new(), Vec::new());
    p.findings = vec![
        finding(FindingKind::PossibleFigure),
        finding(FindingKind::RegionClipsBlock),
    ];
    assert_eq!(page_severity(&p), 2);

    p.findings.push(finding(FindingKind::ZeroRegions));
    assert_eq!(page_severity(&p), 3);

    let mut clean = page(Vec::new(), Vec::new());
    clean.findings.clear();
    assert_eq!(page_severity(&clean), 0);
}

fn prose(id: u32, text: &str) -> score2ebook_core::model::TextBlock {
    score2ebook_core::model::TextBlock {
        id,
        rect: Rect::new(40.0, 100.0, 400.0, 112.0),
        text: text.to_owned(),
        kind: score2ebook_core::model::BlockKind::Prose,
        translation: None,
    }
}

fn score_region() -> score2ebook_core::model::Region {
    score2ebook_core::model::Region {
        id: 1,
        kind: score2ebook_core::model::RegionKind::Score,
        rect: Rect::new(40.0, 200.0, 440.0, 260.0),
        system_ids: Vec::new(),
        caption: None,
        source: score2ebook_core::model::RegionSource::Auto,
        angle_deg: None,
        math: None,
    }
}

fn illegible(page: &Page) -> Option<&Finding> {
    page.findings
        .iter()
        .find(|finding| finding.kind == FindingKind::IllegibleText)
}

#[test]
fn a_private_use_block_is_flagged_with_its_share() {
    let mut p = page(Vec::new(), Vec::new());
    p.text = vec![
        prose(1, "\u{e000}\u{e001}\u{e002}\u{e003}"),
        prose(2, "hola"),
    ];

    attach_invariants(std::slice::from_mut(&mut p));

    let finding = illegible(&p).expect("the garbage block should be flagged");
    assert_eq!(
        finding.detail,
        "50% of the text is private-use or unmapped (1 block)"
    );
}

#[test]
fn a_normal_page_is_not_flagged_as_illegible() {
    let mut p = page(vec![system(0.0)], vec![score_region()]);
    p.text = vec![prose(
        1,
        "La armonía funcional explica el movimiento de las voces",
    )];

    attach_invariants(std::slice::from_mut(&mut p));

    assert!(illegible(&p).is_none(), "{:?}", p.findings);
}

#[test]
fn a_scanned_page_with_a_crop_and_no_text_is_flagged() {
    let mut p = page(Vec::new(), vec![score_region()]);
    p.kind = PageKind::Scanned;

    attach_invariants(std::slice::from_mut(&mut p));

    let finding = illegible(&p).expect("an empty scan with a crop is suspicious");
    assert_eq!(finding.detail, "no readable text on the page");
}

#[test]
fn a_scanned_page_with_a_shadow_of_text_is_flagged_with_its_count() {
    let mut p = page(Vec::new(), vec![score_region()]);
    p.kind = PageKind::Scanned;
    p.text = vec![prose(1, "abc")];

    attach_invariants(std::slice::from_mut(&mut p));

    let finding = illegible(&p).expect("three characters on an A4 page is nothing");
    assert_eq!(finding.detail, "only 3 readable characters on the page");
}

#[test]
fn a_scanned_page_with_enough_text_is_not_flagged() {
    let mut p = page(Vec::new(), vec![score_region()]);
    p.kind = PageKind::Scanned;
    p.text = vec![prose(1, "la armonia funcional explica el movimiento")];

    attach_invariants(std::slice::from_mut(&mut p));

    assert!(illegible(&p).is_none(), "{:?}", p.findings);
}

#[test]
fn a_blank_scan_without_crops_is_not_flagged() {
    let mut p = page(Vec::new(), Vec::new());
    p.kind = PageKind::Scanned;

    attach_invariants(std::slice::from_mut(&mut p));

    assert!(illegible(&p).is_none(), "{:?}", p.findings);
}

#[test]
fn a_full_page_image_scan_is_not_flagged_as_illegible() {
    let mut p = page(Vec::new(), Vec::new());
    p.kind = PageKind::Scanned;
    p.regions = vec![score2ebook_core::model::Region {
        id: 1,
        kind: score2ebook_core::model::RegionKind::Figure,
        rect: Rect::new(0.0, 0.0, 595.0, 842.0),
        system_ids: Vec::new(),
        caption: None,
        source: score2ebook_core::model::RegionSource::Auto,
        angle_deg: None,
        math: None,
    }];

    attach_invariants(std::slice::from_mut(&mut p));

    assert!(illegible(&p).is_none(), "{:?}", p.findings);
}

#[test]
fn a_detected_book_page_is_not_flagged_as_illegible() {
    let (_dir, doc) = detected(FixtureKind::WithChordsAndProse);
    assert!(
        doc.pages[0]
            .findings
            .iter()
            .all(|finding| finding.kind != FindingKind::IllegibleText),
        "{:?}",
        doc.pages[0].findings
    );
}
