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
        page.text.iter().any(|block| block.text.contains("Una foto")),
        "the caption below the photo stays text: {:?}",
        page.text
    );
}
