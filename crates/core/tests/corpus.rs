use std::path::Path;

use score2ebook_core::model::{FindingKind, PageKind, PageLayout};
use score2ebook_core::review;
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
    let chapters = titles
        .iter()
        .filter(|title| title.starts_with("CAPÍTULO"))
        .count();
    let parts = titles
        .iter()
        .filter(|title| title.starts_with("PARTE"))
        .count();
    assert_eq!(chapters, 24, "chapter marks: {titles:#?}");
    assert_eq!(parts, 5, "part marks: {titles:#?}");
    assert!(
        !titles.iter().any(|title| title.contains("Jazz Theory Book")),
        "running header became a chapter: {titles:#?}"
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

    let doce = doc
        .chapters
        .iter()
        .position(|mark| mark.title.starts_with("CAPÍTULO DOCE"))
        .expect("chapter 12 reached the nav");
    let once = doc
        .chapters
        .iter()
        .position(|mark| mark.title.starts_with("CAPÍTULO ONCE"))
        .expect("chapter 11 is in the nav");
    let trece = doc
        .chapters
        .iter()
        .position(|mark| mark.title.starts_with("CAPÍTULO TRECE"))
        .expect("chapter 13 is in the nav");
    assert!(
        once < doce && doce < trece,
        "chapter order: {once}, {doce}, {trece}"
    );

    let with_subtitle = doc
        .chapters
        .iter()
        .filter(|mark| mark.title.contains(" — "))
        .count();
    assert!(
        with_subtitle >= 10,
        "{with_subtitle} chapter marks with a subtitle"
    );
    for mark in &doc.chapters {
        if let Some((label, subtitle)) = mark.title.split_once(" — ") {
            assert!(
                !label.to_lowercase().contains(&subtitle.to_lowercase()),
                "subtitle repeated in {label:?}"
            );
        }
    }

    assert!(
        doc.pages.iter().any(|page| page.kind == PageKind::Scanned
            && page
                .findings
                .iter()
                .any(|finding| finding.kind == FindingKind::MissingDropCap)),
        "no scanned drop cap reached the review queue"
    );

    assert!(doc
        .chapters
        .iter()
        .any(|mark| mark.title.starts_with("PARTE I")));
    assert!(!doc.pages[1]
        .findings
        .iter()
        .any(|finding| finding.kind == FindingKind::PossibleFigure));
    assert_eq!(review::layout(&doc.pages[0]), PageLayout::Image);
    assert_eq!(review::layout(&doc.pages[3]), PageLayout::Text);
    assert_eq!(review::layout(&doc.pages[17]), PageLayout::Mixed);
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
