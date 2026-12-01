use std::path::PathBuf;

use score2ebook_core::model::PageKind;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect, Options};

/// Acceptance against the real book. Gated: runs only when SCORE2EBOOK_CORPUS
/// points at the directory holding the PDFs (see `corpus/README.md`).
#[test]
fn teoria_del_jazz_detects_music_examples() {
    let Ok(dir) = std::env::var("SCORE2EBOOK_CORPUS") else {
        return;
    };
    let pdf = PdfDoc::open(&PathBuf::from(dir).join("born-digital.pdf")).unwrap();
    let doc = detect(&pdf, &Options::default()).unwrap();

    let page = doc
        .pages
        .iter()
        .find(|page| (30..=80).contains(&page.index) && page.regions.len() >= 3)
        .expect("at least one page with three or more examples");

    assert_eq!(page.kind, PageKind::Vector);
    assert!(
        page.regions.len() >= 3,
        "regions: {}",
        page.regions.len()
    );

    for region in &page.regions {
        assert!(
            region.rect.height() > 40.0 && region.rect.height() < 200.0,
            "implausible region height {}",
            region.rect.height()
        );
        assert!(
            region.rect.width() > 100.0,
            "region narrower than a staff: {}",
            region.rect.width()
        );
    }

    let captioned = page
        .regions
        .iter()
        .filter(|region| region.caption.is_some())
        .count();
    assert!(
        captioned >= 1,
        "no caption attached on page {}",
        page.index
    );
}

/// The book has pages with no notation at all; they must not invent regions.
#[test]
fn a_full_page_figure_page_produces_no_regions() {
    let Ok(dir) = std::env::var("SCORE2EBOOK_CORPUS") else {
        return;
    };
    let pdf = PdfDoc::open(&PathBuf::from(dir).join("born-digital.pdf")).unwrap();
    let doc = detect(&pdf, &Options::default()).unwrap();
    let page = doc.pages.iter().find(|page| page.index == 44).unwrap();
    assert!(page.regions.is_empty());
    assert!(!page.text.is_empty());
}
