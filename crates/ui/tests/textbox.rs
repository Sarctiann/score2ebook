//! The text-box endpoint: grouping, splitting, persistence and undo.

use score2ebook_core::model::{BlockKind, Rect, TextBlock};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_testkit::{build_fixture, FixtureKind};
use score2ebook_ui::editor::Editor;

fn editor() -> (tempfile::TempDir, Editor) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(FixtureKind::ProseOnly);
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

/// One page whose two prose lines were detected as a single block, the way a
/// tight line gap joins them.
fn editor_with_joined_lines() -> (tempfile::TempDir, Editor, TextBlock) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(FixtureKind::ProseOnly);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let mut doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    score2ebook_core::project::fill_metadata(&mut doc, &pdf_path);

    let lines: Vec<TextBlock> = doc.pages[0]
        .text
        .iter()
        .filter(|block| block.text.contains("musica"))
        .cloned()
        .collect();
    let joined = TextBlock {
        id: 1,
        rect: lines[0].rect.union(&lines[1].rect),
        text: format!("{} {}", lines[0].text, lines[1].text),
        kind: BlockKind::Prose,
        translation: None,
    };
    doc.pages[0].text = vec![joined.clone()];
    doc.pages[0].flow = None;

    let editor = Editor::new(
        pdf,
        doc,
        Default::default(),
        Some(dir.path().join("book.json")),
        Some(dir.path().join("book.epub")),
    );
    (dir, editor, lines[0].clone())
}

fn post_box(editor: &mut Editor, rect: Rect) -> (u16, serde_json::Value) {
    let body = serde_json::json!({ "rect": rect }).to_string();
    let response = editor.respond("POST", "/api/page/0/text-box", body.as_bytes());
    let status = response.status;
    let value = serde_json::from_slice(&response.body).unwrap_or(serde_json::Value::Null);
    (status, value)
}

fn saved_text(dir: &tempfile::TempDir) -> Vec<String> {
    score2ebook_core::project::Project::load(&dir.path().join("book.json"))
        .unwrap()
        .doc
        .pages[0]
        .text
        .iter()
        .map(|block| block.text.clone())
        .collect()
}

#[test]
fn a_text_box_groups_blocks_and_saves_it() {
    let (dir, mut editor) = editor();
    let page: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    let first = page["text"][0].clone();
    let second = page["text"][1].clone();
    let rect = |block: &serde_json::Value| {
        Rect::new(
            block["rect"]["x0"].as_f64().unwrap() as f32,
            block["rect"]["y0"].as_f64().unwrap() as f32,
            block["rect"]["x1"].as_f64().unwrap() as f32,
            block["rect"]["y1"].as_f64().unwrap() as f32,
        )
    };
    let area = rect(&first).union(&rect(&second)).expand(4.0, 4.0);

    let (status, value) = post_box(&mut editor, area);

    assert_eq!(status, 200);
    assert_eq!(value["merged"], 2, "{value}");
    assert_eq!(value["split"], 0);
    assert_eq!(value["empty"], false);
    let joined = format!(
        "{} {}",
        first["text"].as_str().unwrap(),
        second["text"].as_str().unwrap()
    );
    assert!(value["text"]
        .as_array()
        .unwrap()
        .iter()
        .any(|block| block["text"] == joined));
    assert!(saved_text(&dir).contains(&joined));
    assert_eq!(value["text"].as_array().unwrap().len(), 3);
}

#[test]
fn a_text_box_splits_a_block_and_undo_restores_it() {
    let (dir, mut editor, first_line) = editor_with_joined_lines();
    let page: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    let joined = page["text"][0]["text"].as_str().unwrap().to_owned();

    let (status, value) = post_box(&mut editor, first_line.rect.expand(2.0, 1.0));

    assert_eq!(status, 200);
    assert_eq!(value["split"], 1, "{value}");
    let texts: Vec<String> = value["text"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| block["text"].as_str().unwrap().to_owned())
        .collect();
    assert!(texts.contains(&first_line.text), "{texts:?}");
    assert_eq!(texts.len(), 2, "{texts:?}");

    let response = editor.respond("POST", "/api/page/0/undo", &[]);
    assert_eq!(response.status, 200);
    assert_eq!(saved_text(&dir), vec![joined], "undo restores the block");
}

#[test]
fn a_box_outside_the_page_is_rejected() {
    let (_dir, mut editor) = editor();
    let before: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();

    let (status, _) = post_box(&mut editor, Rect::new(600.0, 100.0, 900.0, 200.0));

    assert_eq!(status, 400);
    let after: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    assert_eq!(after, before);
}
