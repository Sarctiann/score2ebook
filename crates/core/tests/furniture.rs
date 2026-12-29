use score2ebook_core::furniture::{drop_book_running_headers, drop_page_furniture};
use score2ebook_core::model::{BlockKind, Page, PageKind, Rect, TextBlock};

fn page(index: u32, blocks: Vec<TextBlock>) -> Page {
    Page {
        index,
        size: (595.0, 842.0),
        kind: PageKind::Scanned,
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

fn block(text: &str, y: f32) -> TextBlock {
    TextBlock {
        id: 0,
        rect: Rect::new(40.0, y, 300.0, y + 10.0),
        text: text.to_owned(),
        kind: BlockKind::Prose,
        translation: None,
    }
}

#[test]
fn a_top_line_repeated_across_pages_is_a_running_header() {
    let mut pages = vec![
        page(
            0,
            vec![
                block("Acordes de tres voces", 30.0),
                block("prose a", 100.0),
            ],
        ),
        page(
            1,
            vec![
                block("Acordes de tres voces", 30.0),
                block("prose b", 100.0),
            ],
        ),
        page(
            2,
            vec![
                block("Acordes de tres voces", 30.0),
                block("prose c", 100.0),
            ],
        ),
    ];

    drop_page_furniture(&mut pages);
    assert!(pages
        .iter()
        .all(|page| page.text[0].kind == BlockKind::RunningHeader));
}

#[test]
fn a_unique_top_line_stays_prose() {
    let mut pages = vec![page(0, vec![block("Solo una vez", 30.0)])];
    drop_page_furniture(&mut pages);
    assert_eq!(pages[0].text[0].kind, BlockKind::Prose);
}

#[test]
fn a_repeated_chapter_heading_keeps_only_the_first() {
    let mut pages = vec![
        page(
            0,
            vec![block("CAPÍTULO UNO", 30.0), block("prose a", 100.0)],
        ),
        page(
            1,
            vec![block("CAPÍTULO UNO", 30.0), block("prose b", 100.0)],
        ),
        page(
            2,
            vec![block("CAPÍTULO UNO", 30.0), block("prose c", 100.0)],
        ),
    ];
    for page in &mut pages {
        page.text[0].kind = BlockKind::Heading;
    }

    drop_page_furniture(&mut pages);
    assert_eq!(pages[0].text[0].kind, BlockKind::Heading);
    assert!(pages[1..]
        .iter()
        .all(|page| page.text[0].kind == BlockKind::RunningHeader));
}

#[test]
fn a_bare_chapter_label_after_the_title_is_a_running_header() {
    let mut pages = vec![
        page(
            0,
            vec![
                block("CAPÍTULO NUEVE Teoría de las escalas", 30.0),
                block("prose a", 100.0),
            ],
        ),
        page(
            1,
            vec![block("CAPÍTULO NUEVE", 30.0), block("prose b", 100.0)],
        ),
    ];
    for page in &mut pages {
        page.text[0].kind = BlockKind::Heading;
    }

    drop_page_furniture(&mut pages);
    assert_eq!(pages[0].text[0].kind, BlockKind::Heading);
    assert_eq!(pages[1].text[0].kind, BlockKind::RunningHeader);
}

#[test]
fn a_page_number_is_dropped() {
    let mut pages = vec![page(0, vec![block("89", 800.0), block("prose", 100.0)])];
    drop_page_furniture(&mut pages);
    assert_eq!(pages[0].text[0].kind, BlockKind::RunningHeader);
}

#[test]
fn a_numeric_bottom_footnote_is_still_a_page_number() {
    let mut folio = block("14", 800.0);
    folio.kind = BlockKind::Footnote;
    let mut pages = vec![page(0, vec![folio, block("prose", 100.0)])];
    drop_page_furniture(&mut pages);
    assert_eq!(pages[0].text[0].kind, BlockKind::RunningHeader);
}

#[test]
fn a_book_header_with_the_page_folio_is_demoted() {
    let mut header = block("Section 1.8 Networks 57", 110.0);
    header.kind = BlockKind::Heading;
    let mut body = block("1.7.4 Files", 160.0);
    body.kind = BlockKind::Heading;
    let mut pages = vec![page(57, vec![header, body])];
    drop_book_running_headers(&mut pages);
    assert_eq!(pages[0].text[0].kind, BlockKind::RunningHeader);
    assert_eq!(pages[0].text[1].kind, BlockKind::Heading);
}

#[test]
fn a_repeated_book_header_at_a_wide_top_margin_is_demoted() {
    let mut pages: Vec<Page> = (0..3)
        .map(|offset| {
            let mut header = block("Chapter Four Overview", 110.0);
            header.kind = BlockKind::Heading;
            page(40 + offset, vec![header, block("prose body", 160.0)])
        })
        .collect();
    drop_book_running_headers(&mut pages);
    assert!(pages
        .iter()
        .all(|page| page.text[0].kind == BlockKind::RunningHeader));
    assert!(pages
        .iter()
        .all(|page| page.text[1].kind == BlockKind::Prose));
}

#[test]
fn a_unique_book_heading_at_a_wide_top_margin_stays_a_heading() {
    let mut header = block("Chapter 3", 110.0);
    header.kind = BlockKind::Heading;
    let mut pages = vec![page(50, vec![header, block("prose body", 160.0)])];
    drop_book_running_headers(&mut pages);
    assert_eq!(pages[0].text[0].kind, BlockKind::Heading);
}
