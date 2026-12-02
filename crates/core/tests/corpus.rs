use std::path::Path;

use score2ebook_core::model::PageKind;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect, Options};

/// Acceptance against a real book. Gated: runs only when `SCORE2EBOOK_CORPUS`
/// points at a born-digital music-theory PDF (see `corpus/README.md`).
#[test]
fn detects_music_examples_in_a_real_book() {
    let Ok(path) = std::env::var("SCORE2EBOOK_CORPUS") else {
        return;
    };
    let pdf = PdfDoc::open(Path::new(&path)).unwrap();
    let doc = detect(&pdf, &Options::default()).unwrap();

    let page = doc
        .pages
        .iter()
        .find(|page| page.regions.len() >= 3)
        .expect("at least one page with three or more examples");

    assert_eq!(page.kind, PageKind::Vector);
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
    assert!(
        page.regions.iter().any(|region| region.caption.is_some()),
        "no caption attached on page {}",
        page.index
    );

    let titles: Vec<&str> = doc
        .chapters
        .iter()
        .map(|mark| mark.title.as_str())
        .collect();
    assert!(
        (18..=32).contains(&titles.len()),
        "{} chapters: {titles:#?}",
        titles.len()
    );
    assert!(
        titles.iter().any(|title| title.contains("CAPÍTULO")),
        "{titles:#?}"
    );
    for title in &titles {
        let singles = title
            .split_whitespace()
            .filter(|word| word.chars().count() == 1)
            .count();
        assert!(singles < 4, "letter-spaced title: {title:?}");
    }
}

/// A page without notation must not invent regions, and its prose must survive.
#[test]
fn a_page_without_notation_produces_no_regions() {
    let Ok(path) = std::env::var("SCORE2EBOOK_CORPUS") else {
        return;
    };
    let pdf = PdfDoc::open(Path::new(&path)).unwrap();
    let doc = detect(&pdf, &Options::default()).unwrap();

    let page = doc
        .pages
        .iter()
        .find(|page| page.regions.is_empty() && !page.text.is_empty())
        .expect("a text page with no notation");
    assert!(page.regions.is_empty());
}
