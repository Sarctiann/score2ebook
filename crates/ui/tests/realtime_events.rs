//! The editor outbox used by the WebSocket broadcaster.

use score2ebook_core::model::*;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_testkit::{build_fixture, FixtureKind};
use score2ebook_ui::editor::Editor;
use serde_json::{json, Value};

fn finding(detail: &str) -> Finding {
    Finding {
        kind: FindingKind::PossibleFigure,
        detail: detail.to_owned(),
    }
}

fn page(index: u32, findings: Vec<Finding>) -> Page {
    Page {
        index,
        size: (595.0, 842.0),
        kind: PageKind::Vector,
        columns: Vec::new(),
        text: vec![TextBlock {
            id: 1,
            rect: Rect::new(40.0, 80.0, 200.0, 95.0),
            text: "Synthetic paragraph".to_owned(),
            kind: BlockKind::Prose,
            translation: None,
        }],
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
            page(0, vec![finding("first finding")]),
            page(1, vec![finding("second finding")]),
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

#[test]
fn page_mutations_queue_page_changed_with_current_revision() {
    let (_dir, mut editor) = editor();
    let response = editor.respond("PUT", "/api/page/0/text", br#"["Edited"]"#);
    assert_eq!(response.status, 200);
    let revision = serde_json::from_slice::<Value>(&response.body).unwrap()["revision"].clone();
    let events = editor.take_events();
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["type"], "page-changed");
    assert_eq!(events[0]["page"], 0);
    assert_eq!(events[0]["revision"], revision);
    assert_eq!(events[0]["review"], false);
    assert!(editor.take_events().is_empty());
}

#[test]
fn presence_and_settings_mutations_queue_their_events() {
    let (_dir, mut editor) = editor();
    let response = editor.respond(
        "PUT",
        "/api/presence",
        json!({"client": "agent", "page": 1}).to_string().as_bytes(),
    );
    assert_eq!(response.status, 200);
    let events = editor.take_events();
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["type"], "presence-changed");
    assert_eq!(events[0]["presence"]["agent"]["page"], 1);

    let meta = editor.respond("GET", "/api/meta", &[]);
    let settings = serde_json::from_slice::<Value>(&meta.body).unwrap()["settings"].clone();
    let response = editor.respond("PUT", "/api/settings", settings.to_string().as_bytes());
    assert_eq!(response.status, 200);
    let events = editor.take_events();
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["type"], "settings-changed");
}

#[test]
fn review_changes_queue_review_changed_with_unresolved_count() {
    let (_dir, mut editor) = editor();
    let response = editor.respond(
        "PUT",
        "/api/page/0/review",
        br#"{"status":"resolved","record":true}"#,
    );
    assert_eq!(response.status, 200);
    let events = editor.take_events();
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["type"], "review-changed");
    assert_eq!(events[0]["page"], 0);
    assert_eq!(events[0]["unresolved"], 1);

    let response = editor.respond("POST", "/api/review/resolve", b"{}");
    assert_eq!(response.status, 200);
    let events = editor.take_events();
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["type"], "review-changed");
    assert!(events[0].get("page").is_none(), "{events:?}");
    assert_eq!(events[0]["unresolved"], 0);
}

#[test]
fn failed_or_get_requests_do_not_queue_events() {
    let (_dir, mut editor) = editor();
    assert_eq!(editor.respond("GET", "/api/meta", &[]).status, 200);
    assert!(editor.take_events().is_empty());

    assert_eq!(
        editor
            .respond("PUT", "/api/presence", br#"{"client":"other","page":0}"#)
            .status,
        400
    );
    assert!(editor.take_events().is_empty());

    assert_eq!(
        editor
            .respond("PUT", "/api/page/0/text", br#"["a","b"]"#)
            .status,
        400
    );
    assert!(editor.take_events().is_empty());
}
