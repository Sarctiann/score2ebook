use std::path::Path;

use score2ebook_core::bundle::{read_bundle, read_bundle_bytes, write_bundle};
use score2ebook_core::model::{
    Document, PageTranslation, PageTranslationStatus, TextTranslation,
};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_core::project::{
    fill_metadata, Project, Settings, TranslationInfo, TranslationStatus, UiSettings,
    PROJECT_VERSION,
};
use score2ebook_core::series::{sha256_hex, SeriesInfo, SeriesSource};
use score2ebook_ui::session::{Session, SessionRequest};
use serde_json::Value;

fn slice_project(path: &Path, pdf: &[u8]) -> Project {
    let fixture = score2ebook_testkit::build_fixture(score2ebook_testkit::FixtureKind::ProseOnly);
    let source = fixture.path();
    let pdf_doc = PdfDoc::open(source).unwrap();
    let mut doc = detect_pages(&pdf_doc, &Options::default(), None).unwrap();
    fill_metadata(&mut doc, path);
    let first_block = doc
        .pages
        .first_mut()
        .and_then(|page| page.text.first_mut())
        .expect("fixture has a text block");
    first_block.translation = Some(TextTranslation {
        language: "en".to_owned(),
        added: false,
        source_block: None,
    });
    doc.pages[0].translation = Some(PageTranslation {
        status: PageTranslationStatus::Translated,
        updated_at: 1234,
    });
    let mut settings = Settings::default();
    settings.language = "en".to_owned();
    let series = SeriesInfo {
        id: "s2e-0123456789abcdef".to_owned(),
        index: 1,
        total: Some(2),
        parent_bundle: "book.S2E".to_owned(),
        previous_bundle: None,
        source: SeriesSource {
            sha256: sha256_hex(pdf),
            byte_size: pdf.len() as u64,
            total_pages: 1,
        },
        first_page: 0,
        last_page: 0,
        overlap_previous: None,
        overlap_next: Some(score2ebook_core::series::PageRange {
            first_page: 0,
            last_page: 0,
        }),
        trailing_section: Some(score2ebook_core::series::TrailingSection {
            page: 0,
            title: Some("Synthetic".to_owned()),
            incomplete: true,
        }),
        language: "en".to_owned(),
        created_at: 100,
        updated_at: 200,
    };
    Project {
        version: PROJECT_VERSION,
        doc,
        settings,
        ui: UiSettings::default(),
        series: Some(series),
        translation: Some(TranslationInfo {
            source_language: "es".to_owned(),
            target_language: "en".to_owned(),
            source_bundle: Some("book-slice-01.S2E".to_owned()),
            status: TranslationStatus::Complete,
            updated_at: 300,
        }),
    }
}

fn open(dir: &Path, bundle: &Path, pdf: &[u8]) -> Session {
    if !bundle.exists() {
        let project = slice_project(bundle, pdf);
        write_bundle(bundle, pdf, &project).unwrap();
    }
    Session::open(SessionRequest {
        source: bundle.to_path_buf(),
        pages: None,
        project: None,
        output: None,
        overrides: Default::default(),
    })
    .unwrap()
}

fn json_response(session: &mut Session, method: &str, path: &str, body: &[u8]) -> Value {
    let response = session.editor_mut().respond(method, path, body);
    assert_eq!(
        response.status,
        200,
        "{method} {path}: {}",
        String::from_utf8_lossy(&response.body)
    );
    serde_json::from_slice(&response.body).unwrap()
}

#[test]
fn meta_and_page_expose_series_and_translation_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = score2ebook_testkit::build_fixture(score2ebook_testkit::FixtureKind::ProseOnly);
    let pdf = std::fs::read(fixture.path()).unwrap();
    let bundle = dir.path().join("book-slice-01.S2E");
    let original = slice_project(&bundle, &pdf);
    write_bundle(&bundle, &pdf, &original).unwrap();
    let mut session = open(dir.path(), &bundle, &pdf);

    let meta = json_response(&mut session, "GET", "/api/meta", &[]);
    assert_eq!(meta["series"], serde_json::to_value(&original.series).unwrap());
    assert_eq!(
        meta["translation"],
        serde_json::to_value(&original.translation).unwrap()
    );
    assert_eq!(meta["series"]["id"], "s2e-0123456789abcdef");
    assert_eq!(meta["translation"]["target_language"], "en");

    let page = json_response(&mut session, "GET", "/api/page/0", &[]);
    assert_eq!(page["translation"]["status"], "translated");
    assert_eq!(page["translation"]["updated_at"], 1234);
    assert_eq!(page["text"][0]["translation"]["language"], "en");
    assert_eq!(page["text"][0]["translation"]["added"], false);
}

#[test]
fn editing_and_saving_preserves_series_and_translation() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = score2ebook_testkit::build_fixture(score2ebook_testkit::FixtureKind::ProseOnly);
    let pdf = std::fs::read(fixture.path()).unwrap();
    let bundle = dir.path().join("book-slice-01.S2E");
    let original = slice_project(&bundle, &pdf);
    write_bundle(&bundle, &pdf, &original).unwrap();
    let mut session = open(dir.path(), &bundle, &pdf);

    let page = json_response(&mut session, "GET", "/api/page/0", &[]);
    let mut texts: Vec<String> = page["text"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| block["text"].as_str().unwrap().to_owned())
        .collect();
    texts[0].push_str(" edited");
    let body = serde_json::to_vec(&texts).unwrap();
    let edited = json_response(&mut session, "PUT", "/api/page/0/text", &body);
    assert_eq!(edited["text"][0]["text"], texts[0]);

    let regions = page["regions"].clone();
    let body = serde_json::to_vec(&regions).unwrap();
    json_response(&mut session, "PUT", "/api/page/0/regions", &body);
    json_response(&mut session, "POST", "/api/review/resolve", b"{}");
    json_response(&mut session, "POST", "/api/save", b"{}");

    let (_pdf, saved) = read_bundle(&bundle).unwrap();
    assert_eq!(saved.series, original.series);
    assert_eq!(saved.translation, original.translation);
    assert_eq!(
        saved.doc.pages[0].text[0].translation,
        original.doc.pages[0].text[0].translation
    );
    assert_eq!(saved.doc.pages[0].translation, original.doc.pages[0].translation);

    let mut reopened = open(dir.path(), &bundle, &pdf);
    let meta = json_response(&mut reopened, "GET", "/api/meta", &[]);
    assert_eq!(meta["series"], serde_json::to_value(&original.series).unwrap());
    assert_eq!(
        meta["translation"],
        serde_json::to_value(&original.translation).unwrap()
    );
}

#[test]
fn save_download_preserves_series_and_translation() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = score2ebook_testkit::build_fixture(score2ebook_testkit::FixtureKind::ProseOnly);
    let pdf = std::fs::read(fixture.path()).unwrap();
    let bundle = dir.path().join("book-slice-01.S2E");
    let original = slice_project(&bundle, &pdf);
    write_bundle(&bundle, &pdf, &original).unwrap();
    let mut session = open(dir.path(), &bundle, &pdf);

    let saved = json_response(&mut session, "POST", "/api/save", br#"{"download":true}"#);
    assert_eq!(saved["download"], "/download/project");
    let download = session.editor_mut().respond("GET", "/download/project", &[]);
    assert_eq!(download.status, 200);
    let (_pdf, project) = read_bundle_bytes(&download.body).unwrap();
    assert_eq!(project.series, original.series);
    assert_eq!(project.translation, original.translation);
}

#[test]
fn old_bundle_without_series_or_translation_opens_with_nulls_and_saves() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = score2ebook_testkit::build_fixture(score2ebook_testkit::FixtureKind::ProseOnly);
    let pdf = std::fs::read(fixture.path()).unwrap();
    let pdf_doc = PdfDoc::open(fixture.path()).unwrap();
    let mut doc = detect_pages(&pdf_doc, &Options::default(), None).unwrap();
    let bundle = dir.path().join("book.S2E");
    fill_metadata(&mut doc, &bundle);
    let original = Project {
        version: PROJECT_VERSION,
        doc,
        settings: Settings::default(),
        ui: UiSettings::default(),
        series: None,
        translation: None,
    };
    write_bundle(&bundle, &pdf, &original).unwrap();
    let mut session = open(dir.path(), &bundle, &pdf);

    let meta = json_response(&mut session, "GET", "/api/meta", &[]);
    assert!(meta["series"].is_null());
    assert!(meta["translation"].is_null());
    let page = json_response(&mut session, "GET", "/api/page/0", &[]);
    assert!(page["translation"].is_null());
    json_response(&mut session, "POST", "/api/save", b"{}");

    let (_pdf, saved) = read_bundle(&bundle).unwrap();
    assert!(saved.series.is_none());
    assert!(saved.translation.is_none());
    assert!(saved.doc.pages.iter().all(|page| page.translation.is_none()));
    assert!(saved
        .doc
        .pages
        .iter()
        .all(|page| page.text.iter().all(|block| block.translation.is_none())));
}

#[test]
fn changing_settings_language_keeps_series_and_translation_coherent() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = score2ebook_testkit::build_fixture(score2ebook_testkit::FixtureKind::ProseOnly);
    let pdf = std::fs::read(fixture.path()).unwrap();
    let bundle = dir.path().join("book-slice-01.S2E");
    let original = slice_project(&bundle, &pdf);
    write_bundle(&bundle, &pdf, &original).unwrap();
    let mut session = open(dir.path(), &bundle, &pdf);

    let meta = json_response(&mut session, "GET", "/api/meta", &[]);
    let mut settings = meta["settings"].clone();
    settings["language"] = serde_json::json!("fr");
    let body = serde_json::to_vec(&settings).unwrap();
    let updated = json_response(&mut session, "PUT", "/api/settings", &body);
    assert_eq!(updated["settings"]["language"], "fr");

    let meta = json_response(&mut session, "GET", "/api/meta", &[]);
    assert_eq!(meta["settings"]["language"], "fr");
    assert_eq!(meta["series"]["language"], "fr");
    assert_eq!(meta["translation"]["target_language"], "fr");

    json_response(&mut session, "POST", "/api/save", b"{}");
    let (_pdf, saved) = read_bundle(&bundle).unwrap();
    assert_eq!(saved.settings.language, "fr");
    assert_eq!(saved.series.unwrap().language, "fr");
    assert_eq!(saved.translation.unwrap().target_language, "fr");
}
