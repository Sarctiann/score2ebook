use score2ebook_core::chapters::{legacy_marks, marks};
use score2ebook_core::model::{
    BlockKind, ChapterMark, Document, Meta, Page, PageKind, Rect, TextBlock,
};

fn page(index: u32, blocks: Vec<TextBlock>) -> Page {
    Page {
        index,
        size: (595.0, 842.0),
        kind: PageKind::Vector,
        columns: vec![],
        text: blocks,
        systems: vec![],
        regions: vec![],
        absorbed_blocks: 0,
        absorbed: vec![],
        skew_deg: 0.0,
        findings: Vec::new(),
        review: score2ebook_core::model::ReviewStatus::Pending,
        flow: None,
    }
}

fn block(text: &str, kind: BlockKind, y: f32) -> TextBlock {
    TextBlock {
        id: 0,
        rect: Rect::new(40.0, y, 300.0, y + 10.0),
        text: text.to_owned(),
        kind,
    }
}

#[test]
fn one_mark_per_page_and_headings_join() {
    let pages = vec![
        page(0, vec![block("prose", BlockKind::Prose, 100.0)]),
        page(
            1,
            vec![
                block("PARTE II", BlockKind::Heading, 40.0),
                block("CAPITULO DOS", BlockKind::Heading, 70.0),
            ],
        ),
    ];

    assert_eq!(
        marks(&pages),
        vec![ChapterMark {
            page: 1,
            title: "PARTE II — CAPITULO DOS".to_owned(),
        }]
    );
}

#[test]
fn running_headers_do_not_make_marks() {
    let pages = vec![page(
        0,
        vec![
            block("CAPITULO", BlockKind::RunningHeader, 20.0),
            block("prose", BlockKind::Prose, 100.0),
        ],
    )];
    assert!(marks(&pages).is_empty());
}

#[test]
fn legacy_marks_ignore_repeated_headings() {
    let doc = Document {
        source: String::new(),
        meta: Meta {
            title: "Book".to_owned(),
            author: None,
        },
        pages: vec![
            page(0, vec![block("chapter one", BlockKind::Heading, 30.0)]),
            page(1, vec![block("running", BlockKind::Heading, 30.0)]),
            page(2, vec![block("running", BlockKind::Heading, 30.0)]),
            page(3, vec![block("running", BlockKind::Heading, 30.0)]),
            page(4, vec![block("chapter two", BlockKind::Heading, 30.0)]),
        ],
        chapters: vec![],
    };

    assert_eq!(
        legacy_marks(&doc),
        vec![
            ChapterMark {
                page: 0,
                title: "chapter one".to_owned(),
            },
            ChapterMark {
                page: 4,
                title: "chapter two".to_owned(),
            },
        ]
    );
}

#[test]
fn a_decorative_ampersand_does_not_enter_the_nav_title() {
    let pages = vec![page(
        0,
        vec![block("& TERMINOLOGÍA, JERGA", BlockKind::Heading, 40.0)],
    )];
    assert_eq!(marks(&pages)[0].title, "TERMINOLOGÍA, JERGA");
}
