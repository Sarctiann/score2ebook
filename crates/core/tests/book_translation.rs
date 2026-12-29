use score2ebook_core::chapters::sync_heading_marks;
use score2ebook_core::edit::{self, Edit};
use score2ebook_core::epub::chapter_xhtml;
use score2ebook_core::model::*;
use score2ebook_core::pdf::Gray8;
use score2ebook_core::pipeline::build_epub;
use score2ebook_core::render::Image;
use score2ebook_core::textflow::sync_caption_region;

const MARKER: &str = "<<traducción>>";

fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
    Rect::new(x0, y0, x1, y1)
}

fn text(id: u32, rect: Rect, content: &str, kind: BlockKind) -> TextBlock {
    TextBlock {
        id,
        rect,
        text: content.to_owned(),
        kind,
        translation: None,
    }
}

fn page(text_blocks: Vec<TextBlock>, regions: Vec<Region>, absorbed: Vec<TextBlock>) -> Page {
    Page {
        index: 0,
        size: (595.0, 842.0),
        kind: PageKind::Vector,
        columns: vec![rect(40.0, 40.0, 555.0, 800.0)],
        text: text_blocks,
        systems: Vec::new(),
        regions,
        absorbed_blocks: absorbed.len() as u32,
        absorbed,
        skew_deg: 0.0,
        findings: Vec::new(),
        review: ReviewStatus::Pending,
        flow: None,
        translation: None,
        text_repair: None,
    }
}

fn figure_caption(id: u32, caption: &str) -> Region {
    Region {
        id,
        kind: RegionKind::Figure,
        rect: rect(40.0, 200.0, 300.0, 300.0),
        system_ids: Vec::new(),
        caption: Some(caption.to_owned()),
        source: RegionSource::Auto,
        angle_deg: None,
        math: None,
    }
}

fn formula_region(id: u32) -> Region {
    Region {
        id,
        kind: RegionKind::Formula,
        rect: rect(120.0, 360.0, 420.0, 400.0),
        system_ids: Vec::new(),
        caption: None,
        source: RegionSource::Auto,
        angle_deg: None,
        math: Some(MathInfo {
            display: true,
            latex: None,
        }),
    }
}

fn doc_with(pages: Vec<Page>, chapters: Vec<ChapterMark>) -> Document {
    Document {
        source: "book.pdf".to_owned(),
        meta: Meta {
            title: "Synthetic".to_owned(),
            author: None,
        },
        pages,
        chapters,
    }
}

#[test]
fn translated_heading_updates_matching_chapter_mark() {
    let mut doc = doc_with(
        vec![page(
            vec![text(
                1,
                rect(40.0, 60.0, 400.0, 90.0),
                "1.7.4 Files",
                BlockKind::Heading,
            )],
            Vec::new(),
            Vec::new(),
        )],
        vec![
            ChapterMark {
                page: 0,
                title: "1.7.4 Files".to_owned(),
            },
            ChapterMark {
                page: 0,
                title: "Outline only title".to_owned(),
            },
            ChapterMark {
                page: 1,
                title: "Chapter 2".to_owned(),
            },
        ],
    );

    sync_heading_marks(
        &mut doc,
        0,
        &["1.7.4 Files".to_owned()],
        &["1.7.4 Archivos".to_owned()],
    );

    assert_eq!(doc.chapters[0].title, "1.7.4 Archivos");
    assert_eq!(doc.chapters[0].page, 0);
    assert_eq!(doc.chapters[1].title, "Outline only title");
    assert_eq!(doc.chapters[2].title, "Chapter 2");

    let mut joined = doc_with(
        vec![page(
            vec![
                text(
                    1,
                    rect(40.0, 60.0, 400.0, 90.0),
                    "Chapter 3",
                    BlockKind::Heading,
                ),
                text(
                    2,
                    rect(40.0, 100.0, 400.0, 130.0),
                    "Overview",
                    BlockKind::Heading,
                ),
            ],
            Vec::new(),
            Vec::new(),
        )],
        vec![ChapterMark {
            page: 0,
            title: "Chapter 3 — Overview".to_owned(),
        }],
    );
    sync_heading_marks(
        &mut joined,
        0,
        &["Chapter 3".to_owned(), "Overview".to_owned()],
        &["Capítulo 3".to_owned(), "Panorama".to_owned()],
    );
    assert_eq!(joined.chapters[0].title, "Capítulo 3 — Panorama");
}

#[test]
fn translated_caption_updates_region_caption() {
    let mut first = figure_caption(4, "Figure 1. Example");
    first.kind = RegionKind::Figure;
    let mut formula = formula_region(6);
    formula.caption = Some("Unrelated caption".to_owned());
    let mut page = page(
        vec![
            text(
                1,
                rect(40.0, 310.0, 300.0, 330.0),
                "Figure 1. Example",
                BlockKind::Caption,
            ),
            text(
                2,
                rect(40.0, 500.0, 300.0, 520.0),
                "Regular prose with a caption-like phrase.",
                BlockKind::Prose,
            ),
        ],
        vec![first, formula],
        Vec::new(),
    );

    sync_caption_region(
        &mut page,
        &["Figure 1. Example".to_owned()],
        &["Figura 1. Ejemplo".to_owned()],
    );

    assert_eq!(
        page.regions[0].caption.as_deref(),
        Some("Figura 1. Ejemplo")
    );
    assert_eq!(
        page.regions[1].caption.as_deref(),
        Some("Unrelated caption")
    );
    assert_eq!(page.regions[1].kind, RegionKind::Formula);
    assert_eq!(
        page.text[1].text,
        "Regular prose with a caption-like phrase."
    );
}

#[test]
fn code_block_is_not_translatable() {
    let mut page = page(
        vec![
            text(
                1,
                rect(40.0, 60.0, 300.0, 80.0),
                "First paragraph",
                BlockKind::Prose,
            ),
            text(
                5,
                rect(40.0, 100.0, 400.0, 150.0),
                "let x = 1;\n  return x;",
                BlockKind::Code,
            ),
        ],
        Vec::new(),
        Vec::new(),
    );
    let before = page.clone();

    let error = edit::validate_translation_blocks(&page, &[5]).unwrap_err();
    assert_eq!(
        error.to_string(),
        "block 5 is a code listing and is not translatable"
    );
    let mixed = edit::validate_translation_blocks(&page, &[1, 5]).unwrap_err();
    assert_eq!(
        mixed.to_string(),
        "block 5 is a code listing and is not translatable"
    );
    assert_eq!(page, before);
    edit::validate_translation_blocks(&page, &[1]).unwrap();

    edit::set_text(
        &mut page,
        &[
            "First paragraph".to_owned(),
            "let y = 2;\n  return y;".to_owned(),
        ],
    )
    .unwrap();
    assert_eq!(page.text[1].kind, BlockKind::Code);
    assert_eq!(page.text[1].text, "let y = 2;\n  return y;");

    page.flow = Some(vec![FlowRef::Text { block: 1 }, FlowRef::Text { block: 5 }]);
    let doc = doc_with(vec![page], Vec::new());
    let book = build_epub(&doc, &[], "en").unwrap();
    assert_eq!(book.chapters.len(), 1);
    let html = chapter_xhtml(&book.chapters[0], "en");
    assert!(
        html.contains("<pre><code>let y = 2;\n  return y;</code></pre>"),
        "{html}"
    );
}

#[test]
fn formula_and_absorbed_content_are_untouched() {
    let mut page = page(
        vec![
            text(
                1,
                rect(40.0, 60.0, 400.0, 90.0),
                "1.7.4 Files",
                BlockKind::Heading,
            ),
            text(
                2,
                rect(40.0, 310.0, 300.0, 330.0),
                "Figure 1",
                BlockKind::Caption,
            ),
        ],
        vec![figure_caption(4, "Figure 1"), formula_region(6)],
        vec![text(
            7,
            rect(130.0, 365.0, 400.0, 395.0),
            "a2 + b2 = c2",
            BlockKind::Prose,
        )],
    );
    page.flow = Some(vec![
        FlowRef::Text { block: 1 },
        FlowRef::Text { block: 2 },
        FlowRef::Region { region: 6 },
    ]);
    let formula_before = page.regions[1].clone();
    let absorbed_before = page.absorbed.clone();
    let mut doc = doc_with(
        vec![page],
        vec![ChapterMark {
            page: 0,
            title: "1.7.4 Files".to_owned(),
        }],
    );

    {
        let page = &mut doc.pages[0];
        edit::set_text(page, &["1.7.4 Archivos".to_owned(), "Figura 1".to_owned()]).unwrap();
        sync_caption_region(page, &["Figure 1".to_owned()], &["Figura 1".to_owned()]);
    }
    sync_heading_marks(
        &mut doc,
        0,
        &["1.7.4 Files".to_owned()],
        &["1.7.4 Archivos".to_owned()],
    );

    assert_eq!(doc.pages[0].regions[1], formula_before);
    assert_eq!(doc.pages[0].absorbed, absorbed_before);
    assert_eq!(doc.chapters[0].title, "1.7.4 Archivos");
    assert_eq!(doc.pages[0].regions[0].caption.as_deref(), Some("Figura 1"));
}

#[test]
fn marker_is_only_for_image_trapped_text() {
    let mut page = page(
        vec![
            text(
                1,
                rect(40.0, 60.0, 400.0, 90.0),
                "1.7.4 Files",
                BlockKind::Heading,
            ),
            text(
                2,
                rect(40.0, 310.0, 300.0, 330.0),
                "Figure 1",
                BlockKind::Caption,
            ),
            text(
                3,
                rect(40.0, 100.0, 400.0, 130.0),
                "First paragraph",
                BlockKind::Prose,
            ),
        ],
        vec![figure_caption(4, "Figure 1")],
        Vec::new(),
    );
    let before = page.clone();

    for kind in [BlockKind::Heading, BlockKind::Code] {
        let error = edit::apply(
            &mut page,
            &Edit::AddTranslation {
                rect: rect(40.0, 400.0, 300.0, 420.0),
                text: format!("{MARKER} Trapped label"),
                kind,
                language: "en".to_owned(),
                after: None,
            },
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("prose, caption, note or footnote"),
            "{error}"
        );
        assert_eq!(page, before);
    }

    edit::set_text(
        &mut page,
        &[
            "1.7.4 Archivos".to_owned(),
            "Figura 1".to_owned(),
            "Primer párrafo".to_owned(),
        ],
    )
    .unwrap();
    assert!(page
        .text
        .iter()
        .all(|block| !block.text.starts_with(MARKER) && block.translation.is_none()));
    assert_eq!(page.text.len(), 3);

    let added = edit::apply(
        &mut page,
        &Edit::AddTranslation {
            rect: rect(40.0, 400.0, 300.0, 420.0),
            text: format!("{MARKER} Trapped label"),
            kind: BlockKind::Caption,
            language: "en".to_owned(),
            after: Some(FlowRef::Region { region: 4 }),
        },
    )
    .unwrap()
    .unwrap();
    match added {
        score2ebook_core::edit::ItemFocus {
            kind: score2ebook_core::edit::ItemKind::Text,
            id,
        } => {
            let block = page.text.iter().find(|block| block.id == id).unwrap();
            assert_eq!(block.text, format!("{MARKER} Trapped label"));
            assert_eq!(block.translation.as_ref().unwrap().added, true);
        }
        other => panic!("unexpected focus: {other:?}"),
    }
}

#[test]
fn epub_render_book_semantics() {
    let mut book_page = page(
        vec![
            text(
                1,
                rect(40.0, 60.0, 400.0, 90.0),
                "1.7.4 Archivos",
                BlockKind::Heading,
            ),
            text(
                2,
                rect(40.0, 100.0, 400.0, 130.0),
                "Primer párrafo.",
                BlockKind::Prose,
            ),
            text(
                3,
                rect(40.0, 310.0, 300.0, 330.0),
                "Figura 1",
                BlockKind::Caption,
            ),
            text(
                4,
                rect(40.0, 400.0, 400.0, 450.0),
                "let x = 1;\n  return x < 2;",
                BlockKind::Code,
            ),
        ],
        vec![formula_region(10)],
        vec![text(
            7,
            rect(130.0, 365.0, 400.0, 395.0),
            "a2 + b2 = c2",
            BlockKind::Prose,
        )],
    );
    book_page.flow = Some(vec![
        FlowRef::Text { block: 1 },
        FlowRef::Text { block: 2 },
        FlowRef::Text { block: 3 },
        FlowRef::Text { block: 4 },
        FlowRef::Region { region: 10 },
    ]);
    let doc = doc_with(vec![book_page], Vec::new());
    let crop = Image::Gray(Gray8 {
        width: 1,
        height: 1,
        data: vec![0],
    });

    let book = build_epub(&doc, &[(0, crop)], "es").unwrap();
    assert_eq!(book.chapters.len(), 1);
    let html = chapter_xhtml(&book.chapters[0], "es");
    assert!(html.contains("<h2>1.7.4 Archivos</h2>"), "{html}");
    assert!(html.contains("<p class=\"caption\">Figura 1</p>"), "{html}");
    assert!(
        html.contains("<pre><code>let x = 1;\n  return x &lt; 2;</code></pre>"),
        "{html}"
    );
    assert!(
        html.contains("<img src=\"../img/r0.png\" alt=\"Fórmula\"/>"),
        "{html}"
    );
    assert!(!html.contains("a2 + b2"), "{html}");
    assert!(!html.contains(MARKER), "{html}");
}
