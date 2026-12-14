use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_testkit::build_pages;
use score2ebook_ui::editor::Editor;
use score2ebook_ui::progress::Detection;
use serde_json::{json, Value};

fn editor_with_pages(count: usize) -> (tempfile::TempDir, Editor) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_pages(count);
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

fn meta(editor: &mut Editor) -> Value {
    let response = editor.respond("GET", "/api/meta", &[]);
    assert_eq!(response.status, 200);
    serde_json::from_slice(&response.body).unwrap()
}

#[test]
fn agent_and_user_pages_are_independent_in_meta() {
    let (_dir, mut editor) = editor_with_pages(2);
    let body = json!({"client": "agent", "page": 0}).to_string();
    let response = editor.respond("PUT", "/api/presence", body.as_bytes());
    assert_eq!(response.status, 200);
    let body = json!({"client": "user", "page": 1}).to_string();
    assert_eq!(
        editor.respond("PUT", "/api/presence", body.as_bytes()).status,
        200
    );

    let value = meta(&mut editor);
    assert_eq!(value["presence"]["agent"]["page"], 0);
    assert_eq!(value["presence"]["user"]["page"], 1);

    let body = json!({"client": "agent", "page": 1}).to_string();
    assert_eq!(
        editor.respond("PUT", "/api/presence", body.as_bytes()).status,
        200
    );
    let value = meta(&mut editor);
    assert_eq!(value["presence"]["user"]["page"], 1);
    assert_eq!(value["presence"]["agent"]["page"], 1);
}

#[test]
fn presence_rejects_unknown_clients_pages_and_json() {
    let (_dir, mut editor) = editor_with_pages(2);
    for body in [
        json!({"client": "other", "page": 0}).to_string(),
        json!({"client": "agent", "page": 99}).to_string(),
        "{".to_owned(),
    ] {
        assert_eq!(
            editor.respond("PUT", "/api/presence", body.as_bytes()).status,
            400,
            "{body}"
        );
    }
    let value = meta(&mut editor);
    assert!(value["presence"]["agent"].is_null());
    assert!(value["presence"]["user"].is_null());
}

#[test]
fn presence_works_while_detecting_and_is_not_persisted() {
    let (dir, editor) = editor_with_pages(1);
    let detection = Detection::new(1);
    let mut editor = editor.with_detection(detection.clone());
    let body = json!({"client": "agent", "page": 0}).to_string();
    assert_eq!(
        editor.respond("PUT", "/api/presence", body.as_bytes()).status,
        200
    );
    let value = meta(&mut editor);
    assert_eq!(value["progress"]["state"], "detecting");
    assert_eq!(value["presence"]["agent"]["page"], 0);

    let pdf = PdfDoc::open(&dir.path().join("book.pdf")).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    detection.finish(doc);

    let project = dir.path().join("saved.json");
    let save = json!({"project": project}).to_string();
    assert_eq!(
        editor.respond("POST", "/api/save", save.as_bytes()).status,
        200
    );
    let saved = std::fs::read_to_string(&project).unwrap();
    assert!(!saved.contains("presence"), "{saved}");
}

#[test]
fn presence_does_not_bump_page_revisions() {
    let (_dir, mut editor) = editor_with_pages(1);
    let before = meta(&mut editor)["pages"][0]["revision"].clone();
    let body = json!({"client": "agent", "page": 0}).to_string();
    assert_eq!(
        editor.respond("PUT", "/api/presence", body.as_bytes()).status,
        200
    );
    let after = meta(&mut editor)["pages"][0]["revision"].clone();
    assert_eq!(before, after);
}
