//! Undo and redo through the editor's HTTP surface.

use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_testkit::{build_fixture, FixtureKind};
use score2ebook_ui::editor::Editor;

fn editor_for(kind: FixtureKind) -> (tempfile::TempDir, Editor) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(kind);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let mut doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    score2ebook_core::project::fill_metadata(&mut doc, &pdf_path);
    let editor = Editor::new(
        pdf,
        doc,
        Default::default(),
        Some(dir.path().join("book.json")),
        Some(dir.path().join("book.epub")),
    );
    (dir, editor)
}

fn page_value(editor: &mut Editor, index: u32) -> serde_json::Value {
    let response = editor.respond("GET", &format!("/api/page/{index}"), &[]);
    assert_eq!(response.status, 200);
    serde_json::from_slice(&response.body).unwrap()
}

fn body(editor: &mut Editor, method: &str, path: &str, payload: &[u8]) -> serde_json::Value {
    let response = editor.respond(method, path, payload);
    assert_eq!(response.status, 200, "{method} {path} failed");
    serde_json::from_slice(&response.body).unwrap()
}

fn saved(dir: &tempfile::TempDir) -> score2ebook_core::project::Project {
    score2ebook_core::project::Project::load(&dir.path().join("book.json")).unwrap()
}

fn shift_region(page: &serde_json::Value, delta: f64) -> serde_json::Value {
    let mut regions = page["regions"].clone();
    let region = &mut regions[0]["rect"];
    for edge in ["x0", "x1"] {
        let value = region[edge].as_f64().unwrap() + delta;
        region[edge] = serde_json::json!(value);
    }
    regions
}

#[test]
fn undo_restores_a_moved_region_and_redo_moves_it_again() {
    let (dir, mut editor) = editor_for(FixtureKind::WithChords);
    let page = page_value(&mut editor, 0);
    let start = page["regions"][0]["rect"].clone();
    assert_eq!(page["history"]["undo"], 0);

    let moved = body(
        &mut editor,
        "PUT",
        "/api/page/0/regions",
        shift_region(&page, 20.0).to_string().as_bytes(),
    );
    assert_ne!(moved["regions"][0]["rect"], start);
    assert_eq!(page_value(&mut editor, 0)["history"]["undo"], 1);

    let undone = body(&mut editor, "POST", "/api/page/0/undo", &[]);
    assert_eq!(undone["regions"][0]["rect"], start);
    assert_eq!(undone["history"]["undo"], 0);
    assert_eq!(undone["history"]["redo"], 1);
    assert_eq!(saved(&dir).doc.pages[0].regions[0].rect, rect(&start));

    let redone = body(&mut editor, "POST", "/api/page/0/redo", &[]);
    assert_eq!(redone["regions"][0]["rect"], moved["regions"][0]["rect"]);
    assert_eq!(redone["history"]["undo"], 1);
    assert_eq!(redone["history"]["redo"], 0);
}

fn rect(value: &serde_json::Value) -> score2ebook_core::model::Rect {
    score2ebook_core::model::Rect::new(
        value["x0"].as_f64().unwrap() as f32,
        value["y0"].as_f64().unwrap() as f32,
        value["x1"].as_f64().unwrap() as f32,
        value["y1"].as_f64().unwrap() as f32,
    )
}

#[test]
fn undo_restores_an_edited_text() {
    let (dir, mut editor) = editor_for(FixtureKind::WithChordsAndProse);
    let page = page_value(&mut editor, 0);
    let original: Vec<String> = page["text"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| block["text"].as_str().unwrap().to_owned())
        .collect();
    let mut edited = original.clone();
    edited[0] = "otra cosa".to_owned();

    body(
        &mut editor,
        "PUT",
        "/api/page/0/text",
        serde_json::to_vec(&edited).unwrap().as_slice(),
    );
    assert_eq!(saved(&dir).doc.pages[0].text[0].text, "otra cosa");

    let undone = body(&mut editor, "POST", "/api/page/0/undo", &[]);
    assert_eq!(undone["text"][0]["text"], original[0]);
    assert_eq!(saved(&dir).doc.pages[0].text[0].text, original[0]);

    let redone = body(&mut editor, "POST", "/api/page/0/redo", &[]);
    assert_eq!(redone["text"][0]["text"], "otra cosa");
}

#[test]
fn undo_restores_a_flow_reorder() {
    let (_dir, mut editor) = editor_for(FixtureKind::WithChordsAndProse);
    let page = page_value(&mut editor, 0);
    let original = page["flow"].clone();
    let mut reversed = original.as_array().unwrap().clone();
    reversed.reverse();
    assert_ne!(serde_json::Value::Array(reversed.clone()), original);

    let reordered = body(
        &mut editor,
        "PUT",
        "/api/page/0/flow",
        serde_json::json!({ "flow": reversed })
            .to_string()
            .as_bytes(),
    );
    assert_eq!(reordered["flow"], serde_json::Value::Array(reversed));

    let undone = body(&mut editor, "POST", "/api/page/0/undo", &[]);
    assert_eq!(undone["flow"], original);
}

#[test]
fn undo_restores_a_review_status() {
    let (dir, mut editor) = editor_for(FixtureKind::FullPagePhoto);
    body(
        &mut editor,
        "PUT",
        "/api/page/0/review",
        br#"{"status":"resolved"}"#,
    );
    assert_eq!(
        saved(&dir).doc.pages[0].review,
        score2ebook_core::model::ReviewStatus::Resolved
    );

    let undone = body(&mut editor, "POST", "/api/page/0/undo", &[]);
    assert_eq!(undone["review"], "pending");

    let review: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/review", &[]).body).unwrap();
    assert_eq!(review[0]["status"], "pending");
}

#[test]
fn undo_restores_a_structural_edit() {
    let (_dir, mut editor) = editor_for(FixtureKind::WithChordsAndProse);
    let page = page_value(&mut editor, 0);
    let block = page["text"][0].clone();

    let figure = body(
        &mut editor,
        "POST",
        "/api/page/0/edit",
        serde_json::json!({ "op": "figure", "block": block["id"] })
            .to_string()
            .as_bytes(),
    );
    assert_eq!(figure["regions"].as_array().unwrap().len(), 2);

    let undone = body(&mut editor, "POST", "/api/page/0/undo", &[]);
    assert_eq!(undone["regions"].as_array().unwrap().len(), 1);
    assert!(undone["text"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["id"] == block["id"]));

    let redone = body(&mut editor, "POST", "/api/page/0/redo", &[]);
    assert_eq!(redone["regions"].as_array().unwrap().len(), 2);
}

#[test]
fn a_new_edit_after_undo_clears_redo() {
    let (_dir, mut editor) = editor_for(FixtureKind::WithChords);
    let page = page_value(&mut editor, 0);
    body(
        &mut editor,
        "PUT",
        "/api/page/0/regions",
        shift_region(&page, 20.0).to_string().as_bytes(),
    );
    body(&mut editor, "POST", "/api/page/0/undo", &[]);

    let second = body(
        &mut editor,
        "PUT",
        "/api/page/0/regions",
        shift_region(&page, 40.0).to_string().as_bytes(),
    );
    assert_eq!(page_value(&mut editor, 0)["history"]["redo"], 0);

    let response = editor.respond("POST", "/api/page/0/redo", &[]);
    assert_eq!(response.status, 409);
    let page = page_value(&mut editor, 0);
    assert_eq!(page["regions"][0]["rect"], second["regions"][0]["rect"]);
}

#[test]
fn undo_and_redo_without_history_are_refused() {
    let (_dir, mut editor) = editor_for(FixtureKind::WithChords);
    for path in ["/api/page/0/undo", "/api/page/0/redo"] {
        let response = editor.respond("POST", path, &[]);
        assert_eq!(response.status, 409, "{path}");
        assert!(String::from_utf8_lossy(&response.body).starts_with("nothing to "));
    }
}

#[test]
fn the_automatic_visit_does_not_fill_the_history() {
    let (_dir, mut editor) = editor_for(FixtureKind::FullPagePhoto);
    body(
        &mut editor,
        "PUT",
        "/api/page/0/review",
        br#"{"status":"visited","record":false}"#,
    );
    let page = page_value(&mut editor, 0);
    assert_eq!(page["review"], "visited");
    assert_eq!(page["history"]["undo"], 0);

    body(
        &mut editor,
        "PUT",
        "/api/page/0/review",
        br#"{"status":"resolved"}"#,
    );
    assert_eq!(page_value(&mut editor, 0)["history"]["undo"], 1);
}
