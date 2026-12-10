//! Document metadata in the exported package: language and image alt text.

use std::io::Read;

use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_testkit::{build_fixture, FixtureKind};
use score2ebook_ui::editor::Editor;
use zip::ZipArchive;

fn editor() -> (tempfile::TempDir, Editor) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(FixtureKind::WithChordsAndProse);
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

fn meta(editor: &mut Editor) -> serde_json::Value {
    let response = editor.respond("GET", "/api/meta", &[]);
    assert_eq!(response.status, 200);
    serde_json::from_slice(&response.body).unwrap()
}

fn settings_with_language(editor: &mut Editor, language: &str) -> serde_json::Value {
    let mut settings = meta(editor)["settings"].clone();
    settings["language"] = serde_json::json!(language);
    settings
}

fn read_entry(path: &std::path::Path, name: &str) -> String {
    let file = std::fs::File::open(path).unwrap();
    let mut zip = ZipArchive::new(file).unwrap();
    let mut entry = zip.by_name(name).unwrap();
    let mut text = String::new();
    entry.read_to_string(&mut text).unwrap();
    text
}

#[test]
fn the_document_language_reaches_the_preview_and_the_export() {
    let (dir, mut editor) = editor();
    let settings = settings_with_language(&mut editor, "pt-BR");
    let response = editor.respond("PUT", "/api/settings", settings.to_string().as_bytes());
    assert_eq!(response.status, 200);

    let preview = editor.respond("GET", "/api/page/0/preview", &[]);
    assert_eq!(preview.status, 200);
    let xhtml = String::from_utf8_lossy(&preview.body);
    assert!(xhtml.contains("lang=\"pt-BR\""), "{xhtml}");

    let exported = editor.respond("POST", "/api/export", &[]);
    assert_eq!(exported.status, 200);
    let book = dir.path().join("book.epub");
    let opf = read_entry(&book, "OEBPS/content.opf");
    assert!(opf.contains("<dc:language>pt-BR</dc:language>"), "{opf}");

    let chapter = read_entry(&book, "OEBPS/text/ch1.xhtml");
    assert!(chapter.contains("lang=\"pt-BR\""), "{chapter}");
    let alts: Vec<&str> = chapter
        .split("<img ")
        .skip(1)
        .filter_map(|part| part.split("alt=\"").nth(1)?.split('"').next())
        .collect();
    assert!(!alts.is_empty(), "the fixture has a crop: {chapter}");
    assert!(
        alts.iter().all(|alt| !alt.trim().is_empty()),
        "every image needs alt text: {alts:?}"
    );
}

#[test]
fn an_invalid_language_is_rejected() {
    let (_dir, mut editor) = editor();
    for language in ["", "not a tag", "e", "es_ES", "es-", "es-ñ"] {
        let settings = settings_with_language(&mut editor, language);
        let response = editor.respond("PUT", "/api/settings", settings.to_string().as_bytes());
        assert_eq!(response.status, 400, "{language:?} should be refused");
    }
    assert_eq!(meta(&mut editor)["settings"]["language"], "es");
}
