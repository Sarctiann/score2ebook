mod common;

use score2ebook_core::pdf::PdfDoc;

#[test]
fn opens_fixture_and_reports_one_page() {
    let f = common::build_fixture(common::FixtureKind::TwoStaves);
    let doc = PdfDoc::open(f.path()).unwrap();
    assert_eq!(doc.page_count().unwrap(), 1);
    let page = doc.page(0).unwrap();
    let (w, h) = page.size();
    assert!((w - 595.0).abs() < 1.0 && (h - 842.0).abs() < 1.0);
}

#[test]
fn renders_page_to_gray_bitmap_at_requested_scale() {
    let f = common::build_fixture(common::FixtureKind::TwoStaves);
    let doc = PdfDoc::open(f.path()).unwrap();
    let page = doc.page(0).unwrap();
    let img = page.pixmap([2.0, 0.0, 0.0, 2.0, 0.0, 0.0]).unwrap();
    assert_eq!((img.width, img.height), (1190, 1684));
    assert!(img.data.iter().any(|&p| p < 128));
}

#[test]
fn extracts_words_with_points() {
    let f = common::build_fixture(common::FixtureKind::ProseOnly);
    let doc = PdfDoc::open(f.path()).unwrap();
    let words = doc.page(0).unwrap().words().unwrap();
    assert!(words.iter().any(|w| w.text == "Ejemplo"));
    assert!(words.iter().all(|w| w.rect.y0 >= 0.0 && w.rect.y1 <= 842.0));
}

#[test]
fn coordinates_are_top_left_origin() {
    // The fixture writes its first prose line 60 pt below the top edge.
    let f = common::build_fixture(common::FixtureKind::ProseOnly);
    let doc = PdfDoc::open(f.path()).unwrap();
    let words = doc.page(0).unwrap().words().unwrap();
    let top = words.iter().map(|w| w.rect.y0).fold(f32::MAX, f32::min);
    assert!(top < 90.0, "expected a top-left origin, got y0 = {top}");
}
