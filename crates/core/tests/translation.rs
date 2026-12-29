use score2ebook_core::edit::{self, Edit, ItemFocus, ItemKind};
use score2ebook_core::epub::chapter_xhtml;
use score2ebook_core::model::*;
use score2ebook_core::pdf::Gray8;
use score2ebook_core::pipeline::build_epub;
use score2ebook_core::render::Image;
use score2ebook_core::textflow::{resolve_flow, FlowItem};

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

fn fixture_page() -> Page {
    Page {
        index: 0,
        size: (595.0, 842.0),
        kind: PageKind::Vector,
        columns: vec![rect(40.0, 40.0, 555.0, 800.0)],
        text: vec![
            text(
                1,
                rect(40.0, 60.0, 300.0, 80.0),
                "First paragraph",
                BlockKind::Prose,
            ),
            text(
                2,
                rect(40.0, 340.0, 300.0, 360.0),
                "Second paragraph",
                BlockKind::Prose,
            ),
        ],
        systems: Vec::new(),
        regions: vec![Region {
            id: 4,
            kind: RegionKind::Figure,
            rect: rect(40.0, 200.0, 300.0, 300.0),
            system_ids: Vec::new(),
            caption: Some("Figura".to_owned()),
            source: RegionSource::Auto,
            angle_deg: None,
            math: None,
        }],
        absorbed_blocks: 1,
        absorbed: vec![text(
            7,
            rect(60.0, 220.0, 200.0, 240.0),
            "Inside image",
            BlockKind::Prose,
        )],
        skew_deg: 0.0,
        findings: Vec::new(),
        review: ReviewStatus::Pending,
        flow: None,
        translation: None,
        text_repair: None,
    }
}

fn translation_edit(rect: Rect, kind: BlockKind, after: Option<FlowRef>) -> Edit {
    Edit::AddTranslation {
        rect,
        text: format!("{MARKER} Texto traducido"),
        kind,
        language: "en".to_owned(),
        after,
    }
}

#[test]
fn rejects_bad_prefix_kinds_geometry_and_unknown_after() {
    let valid_rect = rect(40.0, 400.0, 300.0, 440.0);
    for bad_text in [
        "No marker".to_owned(),
        MARKER.to_owned(),
        format!("{MARKER}no-space"),
        format!("{MARKER}   "),
    ] {
        let mut page = fixture_page();
        let before = page.clone();
        let error = edit::apply(
            &mut page,
            &Edit::AddTranslation {
                rect: valid_rect,
                text: bad_text,
                kind: BlockKind::Prose,
                language: "en".to_owned(),
                after: None,
            },
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("translation block must start with <<traducción>>"),
            "{error}"
        );
        assert_eq!(page, before);
    }

    for kind in [
        BlockKind::Heading,
        BlockKind::Subheading,
        BlockKind::RunningHeader,
        BlockKind::ListItem,
        BlockKind::Code,
    ] {
        let mut page = fixture_page();
        let before = page.clone();
        let error = edit::apply(&mut page, &translation_edit(valid_rect, kind, None)).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("prose, caption, note or footnote"),
            "{error}"
        );
        assert_eq!(page, before);
    }

    let mut page = fixture_page();
    let before = page.clone();
    let error = edit::apply(
        &mut page,
        &translation_edit(
            rect(50.0, 210.0, 100.0, 230.0),
            BlockKind::Caption,
            None,
        ),
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("translation block must be placed outside image regions"),
        "{error}"
    );
    assert_eq!(page, before);

    for outside in [
        rect(-5.0, 100.0, 50.0, 120.0),
        rect(500.0, 820.0, 700.0, 860.0),
        rect(300.0, 400.0, 100.0, 440.0),
    ] {
        let mut page = fixture_page();
        let before = page.clone();
        let error = edit::apply(
            &mut page,
            &translation_edit(outside, BlockKind::Caption, None),
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("translation block must be placed outside image regions"),
            "{error}"
        );
        assert_eq!(page, before);
    }

    for unknown in [
        FlowRef::Text { block: 999 },
        FlowRef::Region { region: 999 },
    ] {
        let mut page = fixture_page();
        let before = page.clone();
        let error = edit::apply(
            &mut page,
            &translation_edit(valid_rect, BlockKind::Caption, Some(unknown)),
        )
        .unwrap_err();
        let message = error.to_string();
        assert!(
            message.contains("no text block 999") || message.contains("no region 999"),
            "{message}"
        );
        assert_eq!(page, before);
    }
}

#[test]
fn accepts_valid_blocks_and_inserts_flow_after_region_or_text() {
    let valid_rect = rect(40.0, 400.0, 300.0, 440.0);

    let mut page = fixture_page();
    page.flow = Some(vec![
        FlowRef::Text { block: 1 },
        FlowRef::Region { region: 4 },
        FlowRef::Text { block: 2 },
    ]);
    let absorbed_before = page.absorbed.clone();
    let regions_before = page.regions.clone();
    let focus = edit::apply(
        &mut page,
        &translation_edit(
            valid_rect,
            BlockKind::Caption,
            Some(FlowRef::Region { region: 4 }),
        ),
    )
    .unwrap();
    assert_eq!(
        focus,
        Some(ItemFocus {
            kind: ItemKind::Text,
            id: 8
        })
    );
    let added = page.text.last().unwrap();
    assert_eq!(added.id, 8);
    assert_eq!(added.rect, valid_rect);
    assert_eq!(added.kind, BlockKind::Caption);
    assert_eq!(added.text, format!("{MARKER} Texto traducido"));
    assert_eq!(
        added.translation,
        Some(TextTranslation {
            language: "en".to_owned(),
            added: true,
            source_block: Some(4),
        })
    );
    assert_eq!(
        page.flow,
        Some(vec![
            FlowRef::Text { block: 1 },
            FlowRef::Region { region: 4 },
            FlowRef::Text { block: 8 },
            FlowRef::Text { block: 2 },
        ])
    );
    assert_eq!(page.absorbed, absorbed_before);
    assert_eq!(page.regions, regions_before);

    let mut page = fixture_page();
    page.flow = Some(vec![
        FlowRef::Text { block: 1 },
        FlowRef::Region { region: 4 },
        FlowRef::Text { block: 2 },
    ]);
    let focus = edit::apply(
        &mut page,
        &translation_edit(
            valid_rect,
            BlockKind::Note,
            Some(FlowRef::Text { block: 1 }),
        ),
    )
    .unwrap();
    assert_eq!(
        focus,
        Some(ItemFocus {
            kind: ItemKind::Text,
            id: 8
        })
    );
    assert_eq!(
        page.flow,
        Some(vec![
            FlowRef::Text { block: 1 },
            FlowRef::Text { block: 8 },
            FlowRef::Region { region: 4 },
            FlowRef::Text { block: 2 },
        ])
    );

    let mut page = fixture_page();
    let focus = edit::apply(
        &mut page,
        &translation_edit(valid_rect, BlockKind::Prose, None),
    )
    .unwrap();
    assert_eq!(
        focus,
        Some(ItemFocus {
            kind: ItemKind::Text,
            id: 8
        })
    );
    assert_eq!(
        page.text.last().unwrap().translation,
        Some(TextTranslation {
            language: "en".to_owned(),
            added: true,
            source_block: None,
        })
    );
    let flow = page.flow.as_ref().unwrap();
    assert_eq!(flow.last(), Some(&FlowRef::Text { block: 8 }));
    assert!(flow.contains(&FlowRef::Text { block: 1 }));
    assert!(flow.contains(&FlowRef::Region { region: 4 }));
    assert!(flow.contains(&FlowRef::Text { block: 2 }));
    let order: Vec<usize> = (0..page.text.len()).collect();
    let resolved = resolve_flow(&page.text, &page.regions, &order, page.flow.as_deref());
    assert_eq!(resolved.last(), Some(&FlowItem::Text { block: 2 }));
}

#[test]
fn set_text_leaves_existing_translation_flags_intact() {
    let mut page = fixture_page();
    edit::apply(
        &mut page,
        &translation_edit(
            rect(40.0, 400.0, 300.0, 440.0),
            BlockKind::Caption,
            None,
        ),
    )
    .unwrap();
    page.text[0].translation = Some(TextTranslation {
        language: "en".to_owned(),
        added: false,
        source_block: None,
    });
    let before: Vec<Option<TextTranslation>> =
        page.text.iter().map(|block| block.translation.clone()).collect();
    let mut texts: Vec<String> = page.text.iter().map(|block| block.text.clone()).collect();
    texts[0] = "Translated first paragraph".to_owned();
    texts[1] = "Translated second paragraph".to_owned();
    texts[2] = format!("{MARKER} Translated caption");

    edit::set_text(&mut page, &texts).unwrap();

    assert_eq!(page.text[0].text, "Translated first paragraph");
    assert_eq!(page.text[1].text, "Translated second paragraph");
    assert_eq!(page.text[2].text, format!("{MARKER} Translated caption"));
    let after: Vec<Option<TextTranslation>> =
        page.text.iter().map(|block| block.translation.clone()).collect();
    assert_eq!(after, before);
}

#[test]
fn build_epub_emits_added_translation_with_escaped_marker_and_untouched_images() {
    let crop = Image::Gray(Gray8 {
        width: 2,
        height: 2,
        data: vec![0, 255, 255, 0],
    });
    let mut page = fixture_page();
    let added = edit::apply(
        &mut page,
        &Edit::AddTranslation {
            rect: rect(40.0, 400.0, 300.0, 440.0),
            text: format!("{MARKER} Ejemplo 3-31"),
            kind: BlockKind::Caption,
            language: "en".to_owned(),
            after: None,
        },
    )
    .unwrap()
    .unwrap();
    assert_eq!(added.id, 8);
    assert!(page.absorbed.iter().all(|block| block.translation.is_none()));
    let doc = Document {
        source: "book.pdf".to_owned(),
        meta: Meta {
            title: "Synthetic".to_owned(),
            author: None,
        },
        pages: vec![page],
        chapters: Vec::new(),
    };

    let book = build_epub(&doc, &[(0, crop)], "en").unwrap();
    assert_eq!(book.chapters.len(), 1);
    assert!(book.image("r0").is_some());
    let html = chapter_xhtml(&book.chapters[0], "en");
    let first = html.find("First paragraph").unwrap();
    let image = html.find("<img src=\"../img/r0.png\"").unwrap();
    let marker = html
        .find("<p class=\"caption\">&lt;&lt;traducción&gt;&gt; Ejemplo 3-31</p>")
        .unwrap();
    assert!(first < image && image < marker, "{html}");
    assert!(!html.contains("Inside image"), "{html}");
    assert!(!html.contains("<<traducción>>"), "{html}");
}

#[test]
fn build_epub_renders_added_blocks_as_their_kind_in_flow_order() {
    for (kind, expected) in [
        (BlockKind::Prose, "<p>&lt;&lt;traducción&gt;&gt; Note text</p>"),
        (
            BlockKind::Caption,
            "<p class=\"caption\">&lt;&lt;traducción&gt;&gt; Note text</p>",
        ),
        (
            BlockKind::Note,
            "<aside class=\"note\">&lt;&lt;traducción&gt;&gt; Note text</aside>",
        ),
        (
            BlockKind::Footnote,
            "<p class=\"footnote\">&lt;&lt;traducción&gt;&gt; Note text</p>",
        ),
    ] {
        let mut page = Page {
            index: 0,
            size: (595.0, 842.0),
            kind: PageKind::Vector,
            columns: Vec::new(),
            text: vec![text(
                1,
                rect(40.0, 60.0, 300.0, 80.0),
                "First paragraph",
                BlockKind::Prose,
            )],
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
        edit::apply(
            &mut page,
            &Edit::AddTranslation {
                rect: rect(40.0, 400.0, 300.0, 440.0),
                text: format!("{MARKER} Note text"),
                kind,
                language: "en".to_owned(),
                after: None,
            },
        )
        .unwrap();
        let doc = Document {
            source: "book.pdf".to_owned(),
            meta: Meta {
                title: "Synthetic".to_owned(),
                author: None,
            },
            pages: vec![page],
            chapters: Vec::new(),
        };
        let book = build_epub(&doc, &[], "en").unwrap();
        assert_eq!(book.chapters.len(), 1);
        let html = chapter_xhtml(&book.chapters[0], "en");
        let first = html.find("First paragraph").unwrap();
        let marker = html.find(expected).unwrap();
        assert!(first < marker, "{html}");
    }
}
