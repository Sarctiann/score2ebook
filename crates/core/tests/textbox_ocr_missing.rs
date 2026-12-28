//! Without Tesseract a text box is a clear error, not a panic.

use score2ebook_core::model::*;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::textbox::regroup;
use score2ebook_testkit::build_scanned_fixture;

#[test]
fn a_missing_tesseract_is_a_clear_error() {
    std::env::set_var("S2E_TESSERACT", "/nonexistent/tesseract");
    std::env::remove_var("S2E_TESSDATA");

    let fixture = build_scanned_fixture();
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    let mut page = Page {
        index: 0,
        size: (595.0, 842.0),
        kind: PageKind::Scanned,
        columns: Vec::new(),
        text: Vec::new(),
        systems: Vec::new(),
        regions: Vec::new(),
        absorbed_blocks: 0,
        absorbed: Vec::new(),
        skew_deg: 0.0,
        findings: Vec::new(),
        review: ReviewStatus::Pending,
        flow: None,
        translation: None,
        text_repair: None,
    };

    let error = regroup(&pdf, &mut page, Rect::new(40.0, 90.0, 400.0, 140.0)).unwrap_err();

    assert!(error.to_string().contains("tesseract"), "{error}");
}
