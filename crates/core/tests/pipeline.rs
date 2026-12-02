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
fn repeated_headings_do_not_become_chapters() {
    use score2ebook_core::epub::ChapterItem;
    use score2ebook_core::model::{BlockKind, Document, Meta, Page, Rect, TextBlock};

    let heading = |text: &str, y: f32| TextBlock {
        rect: Rect::new(40.0, y, 300.0, y + 10.0),
        text: text.to_owned(),
        kind: BlockKind::Heading,
    };
    let paragraph = |text: &str, y: f32| TextBlock {
        rect: Rect::new(40.0, y, 300.0, y + 10.0),
        text: text.to_owned(),
        kind: BlockKind::Prose,
    };
    let page = |index: u32, blocks: Vec<TextBlock>| Page {
        index,
        size: (595.0, 842.0),
        kind: score2ebook_core::model::PageKind::Vector,
        columns: vec![Rect::new(40.0, 0.0, 555.0, 842.0)],
        text: blocks,
        systems: vec![],
        regions: vec![],
        absorbed_blocks: 0,
    };

    let doc = Document {
        source: String::new(),
        meta: Meta {
            title: "Book".to_owned(),
            author: None,
        },
        pages: vec![
            page(0, vec![heading("chapter one", 30.0), paragraph("a", 60.0)]),
            page(
                1,
                vec![heading("running header", 30.0), paragraph("b", 60.0)],
            ),
            page(
                2,
                vec![heading("running header", 30.0), paragraph("c", 60.0)],
            ),
            page(
                3,
                vec![heading("running header", 30.0), paragraph("d", 60.0)],
            ),
            page(4, vec![heading("chapter two", 30.0), paragraph("e", 60.0)]),
        ],
        chapters: vec![],
    };

    let book = score2ebook_core::pipeline::build_epub(&doc, &[]).unwrap();
    let titles: Vec<_> = book.chapters.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(titles, vec!["chapter one", "chapter two"], "{titles:?}");

    let images = book
        .chapters
        .iter()
        .flat_map(|c| &c.items)
        .filter(|item| matches!(item, ChapterItem::Image { .. }))
        .count();
    assert_eq!(images, 0);
}

#[test]
fn a_real_page_yields_one_clean_chapter_mark() {
    let f = common::build_fixture(common::FixtureKind::ChapterPage);
    let doc = detect(&PdfDoc::open(f.path()).unwrap(), &Options::default()).unwrap();
    assert_eq!(doc.chapters.len(), 1);
    assert_eq!(doc.chapters[0].title, "CAPITULO UNO");
}

#[test]
fn detect_pages_keeps_only_the_selection_and_original_indices() {
    let f = common::build_pages(5);
    let pdf = PdfDoc::open(f.path()).unwrap();
    let selection = score2ebook_core::selection::PageSelection::parse("2,4-5").unwrap();
    let doc = score2ebook_core::pipeline::detect_pages(
        &pdf,
        &Options::default(),
        Some(&selection),
    )
    .unwrap();
    let indices: Vec<u32> = doc.pages.iter().map(|page| page.index).collect();
    assert_eq!(indices, vec![1, 3, 4]);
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
