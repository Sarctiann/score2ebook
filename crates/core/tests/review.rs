use score2ebook_core::model::{
    FindingKind, Page, PageKind, Rect, ReviewStatus, Staff, System,
};
use score2ebook_core::review::attach_invariants;

fn system(angle: f32) -> System {
    System {
        rect: Rect::new(40.0, 300.0, 440.0, 328.0),
        staves: vec![Staff {
            ys: [300.0, 307.0, 314.0, 321.0, 328.0],
            x0: 40.0,
            x1: 440.0,
        }],
        angle_deg: angle,
    }
}

fn page(systems: Vec<System>, regions: Vec<score2ebook_core::model::Region>) -> Page {
    Page {
        index: 0,
        size: (595.0, 842.0),
        kind: PageKind::Vector,
        columns: Vec::new(),
        text: Vec::new(),
        systems,
        regions,
        absorbed_blocks: 0,
        absorbed: Vec::new(),
        skew_deg: 0.0,
        findings: Vec::new(),
        review: ReviewStatus::Pending,
    }
}

#[test]
fn a_system_that_lost_its_regions_is_a_finding() {
    let mut p = page(vec![system(0.0)], Vec::new());
    attach_invariants(std::slice::from_mut(&mut p));
    assert_eq!(p.findings.len(), 1, "{:?}", p.findings);
    assert_eq!(p.findings[0].kind, FindingKind::ZeroRegions);
}

#[test]
fn a_skewed_system_is_a_finding() {
    let mut p = page(vec![system(2.5)], Vec::new());
    attach_invariants(std::slice::from_mut(&mut p));
    assert!(p
        .findings
        .iter()
        .any(|f| f.kind == FindingKind::AngleSpread));
}

#[test]
fn a_page_without_systems_or_regions_has_no_findings() {
    let mut p = page(Vec::new(), Vec::new());
    attach_invariants(std::slice::from_mut(&mut p));
    assert!(p.findings.is_empty());
}
