mod common;

use score2ebook_core::classify::{classify, probe, PageProbe};
use score2ebook_core::model::PageKind;
use score2ebook_core::pdf::PdfDoc;

#[test]
fn full_page_image_is_scanned() {
    let kind = classify(&PageProbe {
        image_cover: 1.0,
        char_count: 900,
        private_use_ratio: 0.0,
    });
    assert_eq!(kind, PageKind::Scanned);
}

#[test]
fn text_only_page_is_vector() {
    let kind = classify(&PageProbe {
        image_cover: 0.0,
        char_count: 400,
        private_use_ratio: 0.02,
    });
    assert_eq!(kind, PageKind::Vector);
}

#[test]
fn small_photo_on_vector_page_is_vector() {
    let kind = classify(&PageProbe {
        image_cover: 0.3,
        char_count: 250,
        private_use_ratio: 0.01,
    });
    assert_eq!(kind, PageKind::Vector);
}

#[test]
fn music_glyph_soup_is_vector() {
    // Private-use glyphs mean a music font is present: born-digital notation.
    let kind = classify(&PageProbe {
        image_cover: 0.05,
        char_count: 120,
        private_use_ratio: 0.6,
    });
    assert_eq!(kind, PageKind::Vector);
}

#[test]
fn vector_fixture_probes_as_no_image_and_plain_ascii() {
    let f = common::build_fixture(common::FixtureKind::TwoStaves);
    let pdf = PdfDoc::open(f.path()).unwrap();
    let probed = probe(&pdf, 0).unwrap();
    assert!(probed.image_cover < 0.01);
    assert!(probed.char_count > 0);
    assert_eq!(probed.private_use_ratio, 0.0);
}
