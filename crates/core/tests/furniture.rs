use score2ebook_core::furniture::drop_page_furniture;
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
    }
}

fn block(text: &str, y: f32) -> TextBlock {
    TextBlock {
        id: 0,
        rect: Rect::new(40.0, y, 300.0, y + 10.0),
        text: text.to_owned(),
        kind: BlockKind::Prose,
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
fn a_repeated_chapter_heading_is_not_demoted() {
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
    assert!(pages
        .iter()
        .all(|page| page.text[0].kind == BlockKind::Heading));
}

#[test]
fn a_page_number_is_dropped() {
    let mut pages = vec![page(0, vec![block("89", 800.0), block("prose", 100.0)])];
    drop_page_furniture(&mut pages);
    assert_eq!(pages[0].text[0].kind, BlockKind::RunningHeader);
}
