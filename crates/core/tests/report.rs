use score2ebook_core::model::{
    BlockKind, ChapterMark, Document, Finding, FindingKind, Meta, Page, PageKind, Rect, Region,
    RegionKind, RegionSource, ReviewStatus, TextBlock,
};
use score2ebook_core::report::summary;
use score2ebook_core::review::attach_invariants;

fn block(x0: f32, y0: f32, x1: f32, y1: f32) -> TextBlock {
    TextBlock {
        id: 0,
        rect: Rect::new(x0, y0, x1, y1),
        text: "texto".to_owned(),
        kind: BlockKind::Prose,
        translation: None,
    }
}

fn region(rect: Rect) -> Region {
    Region {
        id: 1,
        kind: RegionKind::Score,
        rect,
        system_ids: vec![0],
        caption: None,
        source: RegionSource::Auto,
        angle_deg: None,
        math: None,
    }
}

fn document(text: Vec<TextBlock>, regions: Vec<Region>) -> Document {
    Document {
        source: "synthetic".to_owned(),
        meta: Meta {
            title: "title".to_owned(),
            author: None,
        },
        pages: vec![Page {
            index: 0,
            size: (595.0, 842.0),
            kind: PageKind::Vector,
            columns: Vec::new(),
            text,
            systems: Vec::new(),
            regions,
            absorbed_blocks: 0,
            absorbed: Vec::new(),
            skew_deg: 0.0,
            findings: Vec::new(),
            review: score2ebook_core::model::ReviewStatus::Pending,
            flow: None,
            translation: None,
            text_repair: None,
        }],
        chapters: Vec::<ChapterMark>::new(),
    }
}

#[test]
fn text_inside_a_region_is_flagged() {
    let mut doc = document(
        vec![block(50.0, 50.0, 150.0, 60.0)],
        vec![region(Rect::new(40.0, 40.0, 200.0, 200.0))],
    );
    attach_invariants(&mut doc.pages);
    let report = summary(&doc);
    assert!(report
        .flags
        .iter()
        .any(|flag| flag.kind == FindingKind::TextInsideRegion));
}

#[test]
fn text_over_a_region_edge_is_flagged() {
    let mut doc = document(
        vec![block(50.0, 20.0, 150.0, 50.0)],
        vec![region(Rect::new(40.0, 40.0, 200.0, 200.0))],
    );
    attach_invariants(&mut doc.pages);
    let report = summary(&doc);
    assert!(report
        .flags
        .iter()
        .any(|flag| flag.kind == FindingKind::RegionClipsBlock));
}

#[test]
fn text_that_only_touches_the_edge_is_silent() {
    let mut doc = document(
        vec![block(200.0, 50.0, 300.0, 60.0)],
        vec![region(Rect::new(40.0, 40.0, 200.0, 200.0))],
    );
    attach_invariants(&mut doc.pages);
    let report = summary(&doc);
    assert!(!report.flags.iter().any(|flag| matches!(
        flag.kind,
        FindingKind::TextInsideRegion | FindingKind::RegionClipsBlock
    )));
}

#[test]
fn clear_text_next_to_a_region_is_silent() {
    let mut doc = document(
        vec![block(50.0, 10.0, 150.0, 20.0)],
        vec![region(Rect::new(40.0, 40.0, 200.0, 200.0))],
    );
    attach_invariants(&mut doc.pages);
    let report = summary(&doc);
    assert!(!report.flags.iter().any(|flag| matches!(
        flag.kind,
        FindingKind::TextInsideRegion | FindingKind::RegionClipsBlock
    )));
}

#[test]
fn unresolved_pages_are_the_finding_pages_that_are_not_resolved() {
    let mut doc = document(Vec::new(), Vec::new());
    doc.pages[0].findings.push(Finding {
        kind: FindingKind::PossibleFigure,
        detail: "1 candidate".to_owned(),
    });
    doc.pages[0].review = ReviewStatus::Pending;
    let report = summary(&doc);
    assert_eq!(report.unresolved_pages, vec![0]);

    doc.pages[0].review = ReviewStatus::Resolved;
    assert!(summary(&doc).unresolved_pages.is_empty());
}
