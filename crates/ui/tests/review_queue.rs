//! The review queue: severity order, finding payload and bulk resolution.

use score2ebook_core::model::*;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_testkit::{build_fixture, FixtureKind};
use score2ebook_ui::editor::Editor;

fn finding(kind: FindingKind, detail: &str) -> Finding {
    Finding {
        kind,
        detail: detail.to_owned(),
    }
}

fn page(index: u32, findings: Vec<Finding>) -> Page {
    Page {
        index,
        size: (595.0, 842.0),
        kind: PageKind::Vector,
        columns: Vec::new(),
        text: Vec::new(),
        systems: Vec::new(),
        regions: Vec::new(),
        absorbed_blocks: 0,
        absorbed: Vec::new(),
        skew_deg: 0.0,
        findings,
        review: ReviewStatus::Pending,
        flow: None,
        translation: None,
        text_repair: None,
    }
}

/// Three pages, one finding each in different severities, plus a clean page.
fn editor() -> (tempfile::TempDir, Editor) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(FixtureKind::WithChords);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let doc = Document {
        source: pdf_path.display().to_string(),
        meta: Meta {
            title: "Synthetic".to_owned(),
            author: None,
        },
        pages: vec![
            page(
                0,
                vec![finding(
                    FindingKind::PossibleFigure,
                    "1 figure candidate(s)",
                )],
            ),
            page(
                1,
                vec![
                    finding(FindingKind::PossibleFigure, "2 figure candidate(s)"),
                    finding(FindingKind::RegionClipsBlock, "region 2 cuts through text"),
                    finding(FindingKind::MissingDropCap, "possible drop cap, 27 pt tall"),
                ],
            ),
            page(
                2,
                vec![finding(
                    FindingKind::ZeroRegions,
                    "3 systems but no regions",
                )],
            ),
        ],
        chapters: Vec::new(),
    };
    let editor = Editor::new(
        pdf,
        doc,
        Default::default(),
        Some(dir.path().join("book.json")),
        Some(dir.path().join("book.epub")),
    );
    (dir, editor)
}

fn review(editor: &mut Editor) -> Vec<serde_json::Value> {
    let response = editor.respond("GET", "/api/review", &[]);
    assert_eq!(response.status, 200);
    serde_json::from_slice::<serde_json::Value>(&response.body)
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

fn saved(dir: &tempfile::TempDir) -> score2ebook_core::project::Project {
    score2ebook_core::project::Project::load(&dir.path().join("book.json")).unwrap()
}

#[test]
fn the_queue_follows_reading_order() {
    let (dir, mut editor) = editor();
    let pages: Vec<u64> = review(&mut editor)
        .iter()
        .map(|entry| entry["page"].as_u64().unwrap())
        .collect();
    assert_eq!(pages, vec![0, 1, 2], "page order, whatever the severity");

    // Resolving a page keeps it where the book has it, so the row above and
    // below a page always stay its neighbours.
    let response = editor.respond("POST", "/api/review/resolve", br#"{"kind":"possible_figure"}"#);
    assert_eq!(response.status, 200);
    let after: Vec<u64> = serde_json::from_slice::<serde_json::Value>(&response.body)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["page"].as_u64().unwrap())
        .collect();
    assert_eq!(after, vec![0, 1, 2]);
    let _ = dir;
}

#[test]
fn every_entry_names_its_findings_with_kind_detail_and_severity() {
    let (_dir, mut editor) = editor();
    let entries = review(&mut editor);
    let second = entries.iter().find(|entry| entry["page"] == 1).unwrap();
    assert_eq!(second["severity"], 2);
    let findings = second["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 3, "every finding on the page is listed");
    assert!(findings
        .iter()
        .any(|item| item["kind"] == "region_clips_block"
            && item["detail"] == "region 2 cuts through text"));
    assert!(findings
        .iter()
        .any(|item| item["kind"] == "possible_figure"));
    assert!(findings
        .iter()
        .any(|item| item["kind"] == "missing_drop_cap"
            && item["detail"] == "possible drop cap, 27 pt tall"
            && item["severity"] == 1));
    let clips = findings
        .iter()
        .find(|item| item["kind"] == "region_clips_block")
        .unwrap();
    assert_eq!(clips["detail"], "region 2 cuts through text");
    assert_eq!(clips["severity"], 2);
}

#[test]
fn resolving_one_kind_leaves_the_other_pages_pending() {
    let (dir, mut editor) = editor();
    let response = editor.respond(
        "POST",
        "/api/review/resolve",
        br#"{"kind":"possible_figure"}"#,
    );
    assert_eq!(response.status, 200);
    let entries: Vec<serde_json::Value> = serde_json::from_slice(&response.body).unwrap();

    let status = |page: u64| {
        entries.iter().find(|entry| entry["page"] == page).unwrap()["status"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(status(0), "resolved");
    assert_eq!(status(1), "resolved");
    assert_eq!(status(2), "pending");

    let project = saved(&dir);
    assert_eq!(project.doc.pages[0].review, ReviewStatus::Resolved);
    assert_eq!(project.doc.pages[1].review, ReviewStatus::Resolved);
    assert_eq!(project.doc.pages[2].review, ReviewStatus::Pending);
}

#[test]
fn resolving_everything_clears_the_queue() {
    let (dir, mut editor) = editor();
    let response = editor.respond("POST", "/api/review/resolve", b"{}");
    assert_eq!(response.status, 200);
    let entries: Vec<serde_json::Value> = serde_json::from_slice(&response.body).unwrap();
    assert!(entries.iter().all(|entry| entry["status"] == "resolved"));
    assert!(saved(&dir)
        .doc
        .pages
        .iter()
        .all(|page| page.review == ReviewStatus::Resolved));
}

#[test]
fn an_unknown_kind_is_rejected() {
    let (_dir, mut editor) = editor();
    let response = editor.respond("POST", "/api/review/resolve", br#"{"kind":"nonsense"}"#);
    assert_eq!(response.status, 400);
    assert!(review(&mut editor)
        .iter()
        .all(|entry| entry["status"] == "pending"));
}
