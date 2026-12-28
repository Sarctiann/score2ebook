use score2ebook_core::chapters::{legacy_marks, marks, outline_entry_matches};
use score2ebook_core::model::{
    BlockKind, ChapterMark, Document, Meta, Page, PageKind, Rect, TextBlock,
};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect, Options};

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
        translation: None,
        text_repair: None,
    }
}

fn block(text: &str, kind: BlockKind, y: f32) -> TextBlock {
    TextBlock {
        id: 0,
        rect: Rect::new(40.0, y, 300.0, y + 10.0),
        text: text.to_owned(),
        kind,
        translation: None,
    }
}

fn sized_block(text: &str, kind: BlockKind, y: f32, height: f32) -> TextBlock {
    TextBlock {
        id: 0,
        rect: Rect::new(40.0, y, 300.0, y + height),
        text: text.to_owned(),
        kind,
        translation: None,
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

#[test]
fn an_outline_entry_without_a_matching_heading_is_dropped() {
    let text_page = page(
        253,
        vec![block(
            "CAPÍTULO ONCE — Cambios de “I’ve Got Rhythm”",
            BlockKind::Heading,
            40.0,
        )],
    );
    assert!(outline_entry_matches(
        &text_page,
        "CAPÍTULO ONCE — Cambios de “I’ve Got Rhythm”"
    ));
    assert!(outline_entry_matches(&text_page, "CAPÍTULO ONCE"));
    assert!(!outline_entry_matches(&text_page, "Jazz Theory Book - 11-2"));

    let image_page = page(300, Vec::new());
    assert!(outline_entry_matches(&image_page, "Jazz Theory Book - 11-2"));
}

#[test]
fn the_pdf_outline_becomes_the_chapter_marks() {
    let fixture = score2ebook_testkit::build_outline_fixture();
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    let doc = detect(&pdf, &Options::default()).unwrap();
    let marks: Vec<(u32, &str)> = doc
        .chapters
        .iter()
        .map(|mark| (mark.page, mark.title.as_str()))
        .collect();
    assert_eq!(
        marks,
        vec![(0, "Part I"), (1, "Chapter One"), (2, "Chapter Two")]
    );
}

#[test]
fn front_matter_headings_before_the_first_part_do_not_make_marks() {
    let pages = vec![
        page(0, vec![block("TEORÍA DEL JAZZ", BlockKind::Heading, 40.0)]),
        page(1, vec![block("ÍNDICE GENERAL", BlockKind::Heading, 40.0)]),
        page(2, vec![block("PARTE I", BlockKind::Heading, 70.0)]),
        page(3, vec![block("CAPÍTULO UNO", BlockKind::Heading, 40.0)]),
    ];

    let marks = marks(&pages);
    let pages: Vec<u32> = marks.iter().map(|mark| mark.page).collect();
    assert_eq!(pages, vec![2, 3]);
}

#[test]
fn a_chapter_label_without_its_number_borrows_the_next_page() {
    let pages = vec![
        page(
            0,
            vec![
                sized_block("CAPÍTULO", BlockKind::Heading, 30.0, 16.0),
                sized_block("El “comping”", BlockKind::Subheading, 51.0, 25.0),
            ],
        ),
        page(
            1,
            vec![sized_block("CAPÍTULO VEINTIUNO", BlockKind::Heading, 31.0, 11.0)],
        ),
    ];

    let marks = marks(&pages);
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].title, "CAPÍTULO VEINTIUNO — El “comping”");
}

#[test]
fn a_misread_roman_numeral_is_repaired() {
    let pages = vec![page(
        0,
        vec![sized_block("Tema II-V-]", BlockKind::Subheading, 30.0, 28.0)],
    )];
    assert_eq!(marks(&pages)[0].title, "Tema II-V-I");
}

#[test]
fn a_split_title_line_is_joined() {
    let pages = vec![page(
        0,
        vec![
            TextBlock {
                id: 0,
                rect: Rect::new(40.0, 30.0, 150.0, 50.0),
                text: "Acordes".to_owned(),
                kind: BlockKind::Subheading,
                translation: None,
            },
            TextBlock {
                id: 1,
                rect: Rect::new(155.0, 30.0, 300.0, 50.0),
                text: "de tres voces".to_owned(),
                kind: BlockKind::RunningHeader,
                translation: None,
            },
        ],
    )];
    assert_eq!(marks(&pages)[0].title, "Acordes de tres voces");
}

#[test]
fn a_top_subheading_without_a_heading_makes_a_mark() {
    let pages = vec![page(
        0,
        vec![
            sized_block("Los modos mayores", BlockKind::Subheading, 30.0, 28.0),
            sized_block("texto", BlockKind::Prose, 100.0, 12.0),
        ],
    )];
    assert_eq!(marks(&pages)[0].title, "Los modos mayores");
}

#[test]
fn a_subheading_below_the_top_band_does_not_make_a_mark() {
    let pages = vec![page(
        0,
        vec![
            sized_block("Una sección", BlockKind::Subheading, 80.0, 28.0),
            sized_block("texto", BlockKind::Prose, 140.0, 12.0),
        ],
    )];
    assert!(marks(&pages).is_empty());
}

#[test]
fn a_separate_chapter_subtitle_reaches_the_nav() {
    let pages = vec![page(
        0,
        vec![
            sized_block("CAPÍTULO DOS", BlockKind::Heading, 40.0, 22.0),
            sized_block("La escala mayor", BlockKind::Subheading, 65.0, 28.0),
            sized_block("Modos", BlockKind::ListItem, 142.0, 16.0),
        ],
    )];
    assert_eq!(marks(&pages)[0].title, "CAPÍTULO DOS — La escala mayor");
}

#[test]
fn a_chapter_followed_by_body_keeps_a_bare_title() {
    let pages = vec![page(
        0,
        vec![
            sized_block("CAPÍTULO DOS", BlockKind::Heading, 40.0, 22.0),
            sized_block("Empieza aquí el texto", BlockKind::Prose, 70.0, 12.0),
        ],
    )];
    assert_eq!(marks(&pages)[0].title, "CAPÍTULO DOS");
}

#[test]
fn a_subtitle_already_in_the_heading_is_not_repeated() {
    let pages = vec![page(
        0,
        vec![
            sized_block("CAPÍTULO UNO Teoría básica", BlockKind::Heading, 40.0, 22.0),
            sized_block("Teoría básica", BlockKind::Subheading, 65.0, 28.0),
        ],
    )];
    assert_eq!(marks(&pages)[0].title, "CAPÍTULO UNO Teoría básica");
}

#[test]
fn a_subtitle_must_sit_tight_under_the_heading() {
    let pages = vec![page(
        0,
        vec![
            sized_block("CAPÍTULO DOS", BlockKind::Heading, 40.0, 22.0),
            sized_block("Una sección", BlockKind::Subheading, 100.0, 28.0),
        ],
    )];
    assert_eq!(marks(&pages)[0].title, "CAPÍTULO DOS");
}
