use score2ebook_core::model::{PageKind, RegionKind};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_testkit::{build_fixture, FixtureKind};

fn detect(kind: FixtureKind) -> (tempfile::TempDir, score2ebook_core::model::Document) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(kind);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    (dir, doc)
}

#[test]
#[ignore = "figure detection is paused until the hybrid redesign"]
fn a_full_page_photo_becomes_one_figure_and_keeps_its_caption() {
    let (_dir, doc) = detect(FixtureKind::FullPagePhoto);
    let page = &doc.pages[0];
    assert_eq!(page.kind, PageKind::Vector);

    let figures: Vec<_> = page
        .regions
        .iter()
        .filter(|region| region.kind == RegionKind::Figure)
        .collect();
    assert_eq!(figures.len(), 1, "{:?}", page.regions);
    let rect = figures[0].rect;
    assert!(rect.y0 < 130.0 && rect.y1 > 610.0, "{rect:?}");
    assert!(rect.x0 < 110.0 && rect.x1 > 490.0, "{rect:?}");

    assert!(
        page.text
            .iter()
            .any(|block| block.text.contains("Una foto")),
        "the caption below the photo stays text: {:?}",
        page.text
    );
}

#[test]
#[ignore = "figure detection is paused until the hybrid redesign"]
fn a_vector_diagram_is_one_figure_with_its_labels() {
    let (_dir, doc) = detect(FixtureKind::VectorDiagram);
    let page = &doc.pages[0];
    let figures: Vec<_> = page
        .regions
        .iter()
        .filter(|region| region.kind == RegionKind::Figure)
        .collect();
    assert_eq!(figures.len(), 1, "{:?}", page.regions);

    let rect = figures[0].rect;
    for label in ["Ciclo", "C", "G", "Bb", "D"] {
        let block = page
            .text
            .iter()
            .chain(page.absorbed.iter())
            .find(|block| block.text.contains(label))
            .unwrap_or_else(|| panic!("{label} is missing"));
        assert!(rect.intersects(&block.rect), "{label} outside {rect:?}");
    }
    assert!(
        page.absorbed
            .iter()
            .any(|block| block.text.contains("Ciclo")),
        "labels belong to the image: {:?}",
        page.text
    );
    assert!(
        page.absorbed.iter().any(|block| block.text.contains("D")),
        "a label just outside the ink joins the figure: {:?}",
        page.text
    );
    assert!(
        page.text
            .iter()
            .any(|block| block.text.contains("musica teoria")),
        "prose outside the diagram stays text: {:?}",
        page.text
    );
}

#[test]
fn a_scanned_page_is_never_figure_detected() {
    use score2ebook_core::figures::detect_figures;
    use score2ebook_core::raster::Raster;

    let raster = Raster {
        width: 100,
        height: 100,
        data: vec![0; 10_000],
        dpi: 200.0,
        scale: 200.0 / 72.0,
        ink_threshold: 160,
    };
    assert!(detect_figures(&raster, (100.0, 100.0), &[], &[], PageKind::Scanned, 1).is_empty());
}

#[test]
#[ignore = "figure detection is paused until the hybrid redesign"]
fn prose_systems_two_columns_and_rules_do_not_become_figures() {
    for kind in [
        FixtureKind::ProseOnly,
        FixtureKind::PianoSystem,
        FixtureKind::TwoColumn,
        FixtureKind::Rule,
    ] {
        let (_dir, doc) = detect(kind);
        let page = &doc.pages[0];
        assert!(
            page.regions
                .iter()
                .all(|region| region.kind != RegionKind::Figure),
            "{kind:?} produced {:?}",
            page.regions
        );
    }
}
