mod common;

use score2ebook_core::model::PageKind;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect, Options};
use score2ebook_core::report;

#[test]
fn pipeline_on_two_staff_fixture_yields_one_region_and_prose() {
    let f = common::build_fixture(common::FixtureKind::WithChordsAndProse);
    let pdf = PdfDoc::open(f.path()).unwrap();
    let doc = detect(&pdf, &Options::default()).unwrap();
    assert_eq!(doc.pages[0].kind, PageKind::Vector);
    assert_eq!(doc.pages[0].regions.len(), 1);
    assert!(doc.pages[0].regions[0].caption.is_none());
    assert!(doc.pages[0].text.iter().any(|b| b.text.contains("musica")));
}

#[test]
fn prose_only_page_reports_no_regions_and_no_flag() {
    let f = common::build_fixture(common::FixtureKind::ProseOnly);
    let doc = detect(&PdfDoc::open(f.path()).unwrap(), &Options::default()).unwrap();
    assert!(doc.pages[0].regions.is_empty());
    assert!(report::summary(&doc).flags.is_empty());
}

#[test]
fn chord_symbol_never_survives_as_text() {
    let f = common::build_fixture(common::FixtureKind::WithChords);
    let doc = detect(&PdfDoc::open(f.path()).unwrap(), &Options::default()).unwrap();
    assert!(doc.pages[0].text.iter().all(|b| !b.text.contains("G-7")));
    assert_eq!(doc.pages[0].absorbed_blocks, 1);
}

#[test]
fn caption_is_attached_and_kept_as_text() {
    let f = common::build_fixture(common::FixtureKind::WithCaption);
    let doc = detect(&PdfDoc::open(f.path()).unwrap(), &Options::default()).unwrap();
    assert_eq!(
        doc.pages[0].regions[0].caption.as_deref(),
        Some("Ejemplo 3-31")
    );
    assert!(doc.pages[0]
        .text
        .iter()
        .any(|b| b.text.trim() == "Ejemplo 3-31"));
}

#[test]
fn render_all_yields_one_crop_per_region() {
    let f = common::build_fixture(common::FixtureKind::WithChords);
    let pdf = PdfDoc::open(f.path()).unwrap();
    let doc = detect(&pdf, &Options::default()).unwrap();
    let crops = score2ebook_core::pipeline::render_all(&pdf, &doc, &Options::default()).unwrap();
    assert_eq!(crops.len(), 1);
    assert_eq!(crops[0].1.width, 1400);
}
