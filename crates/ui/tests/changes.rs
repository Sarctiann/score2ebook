use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_testkit::build_fixture;
use score2ebook_ui::editor::Editor;
use serde_json::Value;

fn editor() -> (tempfile::TempDir, Editor) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(score2ebook_testkit::FixtureKind::VectorDiagram);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let editor = Editor::new(
        pdf,
        doc,
        Default::default(),
        Some(dir.path().join("book.json")),
        Some(dir.path().join("book.epub")),
    );
    (dir, editor)
}

fn json_body(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

#[test]
fn successful_mutations_are_recorded_with_origin_page_and_summary() {
    let (_dir, mut editor) = editor();
    let page: Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    let mut texts: Vec<String> = page["text"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| block["text"].as_str().unwrap().to_owned())
        .collect();
    texts[0].push_str(" changed");
    let body = serde_json::to_vec(&texts).unwrap();
    assert_eq!(
        editor
            .respond_as("PUT", "/api/page/0/text", &body, Some("user"))
            .status,
        200
    );

    assert_eq!(
        editor
            .respond_as("POST", "/api/review/resolve", b"{}", Some("user"))
            .status,
        200
    );

    let response = editor.respond_as("GET", "/api/changes?since=0", &[], Some("other"));
    assert_eq!(response.status, 200);
    let value = json_body(&response.body);
    assert_eq!(value["latest"], 2);
    assert_eq!(value["truncated"], false);
    let changes = value["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0]["seq"], 1);
    assert_eq!(changes[0]["client"], "user");
    assert_eq!(changes[0]["kind"], "page.text");
    assert_eq!(changes[0]["page"], 0);
    assert_eq!(changes[0]["summary"], "page index 0: text edited");
    assert_eq!(changes[1]["kind"], "review.resolve");
    assert_eq!(changes[1]["summary"], "review queue resolved");
}

#[test]
fn failed_requests_and_gets_are_not_recorded() {
    let (_dir, mut editor) = editor();
    assert_eq!(
        editor
            .respond_as("PUT", "/api/page/0/text", b"{", Some("user"))
            .status,
        400
    );
    assert_eq!(editor.respond("GET", "/api/meta", &[]).status, 200);
    let response = editor.respond_as("GET", "/api/changes?since=0", &[], Some("other"));
    let value = json_body(&response.body);
    assert_eq!(value["latest"], 0);
    assert!(value["changes"].as_array().unwrap().is_empty());
}

#[test]
fn changes_route_excludes_caller_and_validates_since() {
    let (_dir, mut editor) = editor();
    assert_eq!(
        editor
            .respond_as("POST", "/api/review/resolve", b"{}", Some("user"))
            .status,
        200
    );

    let own = editor.respond_as("GET", "/api/changes?since=0", &[], Some("user"));
    let own = json_body(&own.body);
    assert_eq!(own["latest"], 1);
    assert!(own["changes"].as_array().unwrap().is_empty());

    let other = editor.respond_as("GET", "/api/changes?since=0", &[], Some("other"));
    let other = json_body(&other.body);
    assert_eq!(other["changes"].as_array().unwrap().len(), 1);

    let bad = editor.respond_as("GET", "/api/changes?since=nope", &[], Some("other"));
    assert_eq!(bad.status, 400);
}

#[test]
fn changes_route_without_since_initializes_cursor() {
    let (_dir, mut editor) = editor();
    editor.respond_as("POST", "/api/review/resolve", b"{}", Some("user"));
    let response = editor.respond_as("GET", "/api/changes", &[], Some("other"));
    let value = json_body(&response.body);
    assert_eq!(value["latest"], 1);
    assert_eq!(value["truncated"], false);
    assert!(value["changes"].as_array().unwrap().is_empty());
}

#[test]
fn direct_respond_defaults_to_local_origin() {
    let (_dir, mut editor) = editor();
    assert_eq!(
        editor
            .respond("POST", "/api/review/resolve", b"{}")
            .status,
        200
    );
    let response = editor.respond_as("GET", "/api/changes?since=0", &[], Some("other"));
    let value = json_body(&response.body);
    assert_eq!(value["changes"][0]["client"], "local");
}

#[test]
fn truncation_is_reported_after_more_than_max_entries() {
    let (_dir, mut editor) = editor();
    for _ in 0..=score2ebook_ui::changes::MAX_CHANGE_LOG {
        assert_eq!(
            editor
                .respond_as("POST", "/api/review/resolve", b"{}", Some("user"))
                .status,
            200
        );
    }
    let response = editor.respond_as("GET", "/api/changes?since=0", &[], Some("other"));
    let value = json_body(&response.body);
    assert_eq!(value["truncated"], true);
    let changes = value["changes"].as_array().unwrap();
    assert_eq!(changes.len(), score2ebook_ui::changes::MAX_CHANGE_LOG);
    assert_eq!(changes[0]["seq"], 2);
}

#[test]
fn presence_and_view_changes_are_not_journaled() {
    let (_dir, mut editor) = editor();
    let meta: Value =
        serde_json::from_slice(&editor.respond("GET", "/api/meta", &[]).body).unwrap();
    let ui = meta["ui"].to_string();
    let user = br#"{"client":"user","page":0}"#;
    let agent = br#"{"client":"agent","status":"working"}"#;
    assert_eq!(
        editor
            .respond_as("PUT", "/api/presence", user, Some("user"))
            .status,
        200
    );
    assert_eq!(
        editor
            .respond_as("PUT", "/api/presence", agent, Some("mcp-123"))
            .status,
        200
    );
    assert_eq!(
        editor
            .respond_as("PUT", "/api/ui", ui.as_bytes(), Some("user"))
            .status,
        200
    );
    let response = editor.respond_as("GET", "/api/changes?since=0", &[], Some("other"));
    let value = json_body(&response.body);
    assert_eq!(value["latest"], 0);
    assert!(value["changes"].as_array().unwrap().is_empty());
}
