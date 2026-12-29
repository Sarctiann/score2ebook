use score2ebook_core::chapters::{book_marks, promote_outline_headings};
use score2ebook_core::model::{BlockKind, ChapterMark, Page, PageKind, Rect, TextBlock};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_core::project::DetectionMode;
use score2ebook_testkit::{build_outline_fixture, build_styled_pages, StyledRun};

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
        rect: Rect::new(40.0, y, 400.0, y + 12.0),
        text: text.to_owned(),
        kind,
        translation: None,
    }
}

fn mark(page: u32, title: &str) -> ChapterMark {
    ChapterMark {
        page,
        title: title.to_owned(),
    }
}

fn book_options() -> Options {
    Options {
        detection_mode: DetectionMode::Book,
        ..Options::default()
    }
}

#[test]
fn book_marks_use_only_heading_blocks() {
    let pages = vec![
        page(0, vec![block("1.7.4 Files", BlockKind::Heading, 40.0)]),
        page(
            1,
            vec![
                block("Chapter 3", BlockKind::Heading, 40.0),
                block("Overview", BlockKind::Heading, 70.0),
                block("A Subheading", BlockKind::Subheading, 110.0),
            ],
        ),
        page(
            2,
            vec![
                block("Subheading only", BlockKind::Subheading, 40.0),
                block("Regular prose body.", BlockKind::Prose, 100.0),
            ],
        ),
        page(
            3,
            vec![
                block("Chapter 3", BlockKind::RunningHeader, 20.0),
                block("Chapter 4", BlockKind::Heading, 80.0),
            ],
        ),
    ];

    assert_eq!(
        book_marks(&pages),
        vec![
            mark(0, "1.7.4 Files"),
            mark(1, "Chapter 3 — Overview"),
            mark(3, "Chapter 4"),
        ]
    );
}

#[test]
fn outline_promotes_matching_heading_but_never_orphan_page() {
    let mut pages = vec![
        page(0, vec![block("Part I", BlockKind::Prose, 60.0)]),
        page(
            1,
            vec![
                block("Longer prose paragraph that matches nothing.", BlockKind::Prose, 60.0),
                block("Chapter One", BlockKind::Prose, 100.0),
                block("Unrelated prose line", BlockKind::Prose, 140.0),
            ],
        ),
        page(
            2,
            vec![block(
                "A long sentence mentioning Orphan label inside prose.",
                BlockKind::Prose,
                60.0,
            )],
        ),
    ];
    let outline = vec![
        (0, "Part I".to_owned()),
        (1, "Chapter One".to_owned()),
        (2, "Orphan label".to_owned()),
        (9, "Missing page".to_owned()),
    ];

    promote_outline_headings(&mut pages, &outline);

    assert_eq!(pages[0].text[0].kind, BlockKind::Heading);
    assert_eq!(pages[1].text[1].kind, BlockKind::Heading);
    assert_eq!(pages[1].text[2].kind, BlockKind::Prose);
    assert_eq!(pages[2].text[0].kind, BlockKind::Prose);
    assert_eq!(
        book_marks(&pages),
        vec![mark(0, "Part I"), mark(1, "Chapter One")]
    );

    let fixture = build_outline_fixture();
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    let doc = detect_pages(&pdf, &book_options(), None).unwrap();
    let titles: Vec<(u32, &str)> = doc
        .chapters
        .iter()
        .map(|mark| (mark.page, mark.title.as_str()))
        .collect();
    assert_eq!(
        titles,
        vec![(0, "Part I"), (1, "Chapter One"), (2, "Chapter Two")]
    );
}

#[test]
fn folio_headers_in_a_wide_top_margin_are_not_marks() {
    let page_runs = |index: u32, heading: Option<(&str, f32)>| {
        let mut runs = vec![
            StyledRun::new(
                "Prose explains the pipeline on this page",
                40.0,
                300.0,
                11.0,
                "helv",
            ),
            StyledRun::new(
                &format!("Section 1.2 Overview {index}"),
                40.0,
                110.0,
                11.0,
                "helv",
            ),
        ];
        if let Some((text, size)) = heading {
            runs.push(StyledRun::new(text, 40.0, 160.0, size, "helv"));
        }
        runs
    };
    let fixture = build_styled_pages(&[
        page_runs(0, None),
        page_runs(1, Some(("1.7.4 Files", 16.0))),
        page_runs(2, None),
        page_runs(3, Some(("Chapter 3", 16.0))),
    ])
    .unwrap();
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    let doc = detect_pages(&pdf, &book_options(), None).unwrap();

    for page in &doc.pages[1..] {
        let header = page
            .text
            .iter()
            .find(|block| block.text.starts_with("Section 1.2 Overview"))
            .unwrap_or_else(|| panic!("missing header on page {}", page.index));
        assert_eq!(header.kind, BlockKind::RunningHeader, "page {}", page.index);
    }
    assert_eq!(
        doc.chapters,
        vec![mark(1, "1.7.4 Files"), mark(3, "Chapter 3")]
    );
}

#[test]
fn running_header_repeated_at_top_is_not_a_mark() {
    let repeated = "Solutions to Practice Problems";
    let body = "Prose explains how the pipeline works on this page";
    let page_runs = |header: bool, heading: Option<(&str, f32)>| {
        let mut runs = vec![StyledRun::new(body, 40.0, 300.0, 11.0, "helv")];
        if header {
            runs.push(StyledRun::new(repeated, 40.0, 30.0, 11.0, "helv"));
        }
        if let Some((text, size)) = heading {
            runs.push(StyledRun::new(text, 40.0, 120.0, size, "hebo"));
        }
        runs
    };
    // Page 0 is the book cover; the repeated header sits on pages 1..=3.
    let fixture = build_styled_pages(&[
        page_runs(false, None),
        page_runs(true, Some(("1.7.4 Files", 16.0))),
        page_runs(true, Some(("Chapter 3", 16.0))),
        page_runs(true, None),
    ])
    .unwrap();
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    let doc = detect_pages(&pdf, &book_options(), None).unwrap();

    for page in &doc.pages[1..] {
        let header = page
            .text
            .iter()
            .find(|block| block.text == repeated)
            .unwrap_or_else(|| panic!("missing repeated top line on page {}", page.index));
        assert_eq!(header.kind, BlockKind::RunningHeader);
    }
    assert_eq!(
        doc.chapters,
        vec![mark(1, "1.7.4 Files"), mark(2, "Chapter 3")]
    );
    assert!(doc
        .chapters
        .iter()
        .all(|mark| mark.title != repeated));
}
