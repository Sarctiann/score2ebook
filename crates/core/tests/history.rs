//! Undo/redo for one page: whole-page snapshots.

use score2ebook_core::model::*;
use score2ebook_core::project::{PageHistory, HISTORY_LIMIT};

fn page() -> Page {
    Page {
        index: 0,
        size: (595.0, 842.0),
        kind: PageKind::Vector,
        columns: Vec::new(),
        text: vec![TextBlock {
            id: 1,
            rect: Rect::new(40.0, 60.0, 555.0, 96.0),
            text: "La armonía funcional".to_owned(),
            kind: BlockKind::Prose,
            translation: None,
        }],
        systems: Vec::new(),
        regions: vec![Region {
            id: 1,
            kind: RegionKind::Score,
            rect: Rect::new(40.0, 200.0, 400.0, 260.0),
            system_ids: vec![0],
            caption: None,
            source: RegionSource::Auto,
            angle_deg: None,
            math: None,
        }],
        absorbed_blocks: 0,
        absorbed: Vec::new(),
        skew_deg: 0.0,
        findings: Vec::new(),
        review: ReviewStatus::Pending,
        flow: Some(vec![FlowRef::Text { block: 1 }]),
        translation: None,
        text_repair: None,
    }
}

#[test]
fn undo_swaps_the_page_for_the_snapshot_and_redo_brings_it_back() {
    let mut page = page();
    let mut history = PageHistory::default();
    history.record(page.clone());
    page.regions[0].rect = Rect::new(80.0, 200.0, 400.0, 260.0);

    assert!(history.undo(&mut page));
    assert_eq!(page.regions[0].rect, Rect::new(40.0, 200.0, 400.0, 260.0));
    assert_eq!(history.undo_len(), 0);
    assert_eq!(history.redo_len(), 1);

    assert!(history.redo(&mut page));
    assert_eq!(page.regions[0].rect, Rect::new(80.0, 200.0, 400.0, 260.0));
    assert_eq!(history.undo_len(), 1);
    assert_eq!(history.redo_len(), 0);
}

#[test]
fn undo_and_redo_report_when_there_is_nothing_to_swap() {
    let mut page = page();
    let before = page.clone();
    let mut history = PageHistory::default();
    assert!(!history.undo(&mut page));
    assert!(!history.redo(&mut page));
    assert_eq!(page, before);
}

#[test]
fn a_snapshot_covers_text_flow_and_review_state() {
    let mut page = page();
    let mut history = PageHistory::default();
    history.record(page.clone());

    page.text[0].text = "Otra cosa".to_owned();
    page.review = ReviewStatus::Resolved;
    page.flow = Some(vec![FlowRef::Region { region: 1 }]);

    assert!(history.undo(&mut page));
    assert_eq!(page.text[0].text, "La armonía funcional");
    assert_eq!(page.review, ReviewStatus::Pending);
    assert_eq!(page.flow, Some(vec![FlowRef::Text { block: 1 }]));
}

#[test]
fn a_new_change_clears_the_redo_stack() {
    let mut page = page();
    let mut history = PageHistory::default();
    history.record(page.clone());
    page.regions.clear();
    history.undo(&mut page);
    assert_eq!(history.redo_len(), 1);

    history.record(page.clone());
    assert_eq!(history.redo_len(), 0);
    assert!(!history.redo(&mut page));
}

#[test]
fn the_history_keeps_only_the_most_recent_steps() {
    let mut page = page();
    let mut history = PageHistory::default();
    for step in 0..HISTORY_LIMIT + 3 {
        history.record(page.clone());
        page.text[0].text = format!("paso {step}");
    }
    assert_eq!(history.undo_len(), HISTORY_LIMIT);

    // The oldest steps were dropped: undoing to the limit leaves the page at
    // the earliest snapshot that was kept, not at the original.
    for _ in 0..HISTORY_LIMIT {
        assert!(history.undo(&mut page));
    }
    assert!(!history.undo(&mut page));
    assert_eq!(page.text[0].text, "paso 2");
}
