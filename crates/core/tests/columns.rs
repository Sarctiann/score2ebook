mod common;

use std::path::Path;

use score2ebook_core::columns::detect_columns;
use score2ebook_core::model::Rect;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::raster::page_raster;

fn columns_of(path: &Path) -> Vec<Rect> {
    let doc = PdfDoc::open(path).unwrap();
    let (width, height) = doc.page(0).unwrap().size();
    let raster = page_raster(&doc, 0, 200.0).unwrap();
    detect_columns(&raster, (width, height))
}

#[test]
fn single_column_page_yields_one_band() {
    let f = common::build_fixture(common::FixtureKind::ProseOnly);
    let cols = columns_of(f.path());
    assert_eq!(cols.len(), 1);
    assert!(cols[0].width() > 400.0);
}

#[test]
fn two_column_page_yields_two_bands_split_at_gutter() {
    let f = common::build_fixture(common::FixtureKind::TwoColumn);
    let cols = columns_of(f.path());
    assert_eq!(cols.len(), 2);
    assert!(cols[0].x1 < cols[1].x0);
    assert!((cols[0].x1 - 285.0).abs() < 6.0);
}

#[test]
fn narrow_centered_text_is_not_split() {
    let f = common::build_fixture(common::FixtureKind::ProseOnly);
    let cols = columns_of(f.path());
    assert_eq!(cols.len(), 1);
}

#[test]
fn a_single_page_wide_rule_is_one_band() {
    let f = common::build_fixture(common::FixtureKind::Rule);
    let cols = columns_of(f.path());
    assert_eq!(cols.len(), 1);
    assert!((cols[0].x0 - 40.0).abs() < 2.0);
    assert!((cols[0].x1 - 555.0).abs() < 2.0);
}
