use std::io::Write;
use std::path::{Path, PathBuf};

use score2ebook_core::bundle::read_bundle;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_core::project::{DetectionMode, Project, Settings, PROJECT_VERSION};
use score2ebook_testkit::{build_fixture, build_styled_fixture, FixtureKind, StyledRun};
use score2ebook_ui::session::{Session, SessionRequest, SettingsOverrides};
use serde_json::{json, Value};

fn pdf_fixture(dir: &Path, kind: FixtureKind) -> PathBuf {
    let source = build_fixture(kind);
    let pdf = dir.join("book.pdf");
    std::fs::copy(source.path(), &pdf).unwrap();
    pdf
}

fn open_pdf(pdf: &Path, detection_mode: Option<DetectionMode>) -> Session {
    Session::open(SessionRequest {
        source: pdf.to_path_buf(),
        pages: None,
        project: None,
        output: None,
        overrides: SettingsOverrides {
            detection_mode,
            ..SettingsOverrides::default()
        },
    })
    .unwrap()
}

fn open_bundle(bundle: &Path) -> Session {
    Session::open(SessionRequest {
        source: bundle.to_path_buf(),
        pages: None,
        project: None,
        output: None,
        overrides: SettingsOverrides::default(),
    })
    .unwrap()
}

fn meta(session: &mut Session) -> Value {
    let response = session.editor_mut().respond("GET", "/api/meta", &[]);
    assert_eq!(response.status, 200);
    serde_json::from_slice(&response.body).unwrap()
}

fn wait_ready(session: &mut Session) -> Value {
    for _ in 0..500 {
        let meta = meta(session);
        match meta["progress"]["state"].as_str() {
            Some("ready") => return meta,
            Some("failed") => panic!("detection failed: {}", meta["progress"]["error"]),
            _ => std::thread::sleep(std::time::Duration::from_millis(20)),
        }
    }
    panic!("detection did not finish");
}

fn page_snapshot(session: &mut Session, index: u32) -> Value {
    let response = session
        .editor_mut()
        .respond("GET", &format!("/api/page/{index}"), &[]);
    assert_eq!(response.status, 200);
    let mut value: Value = serde_json::from_slice(&response.body).unwrap();
    if let Some(page) = value.as_object_mut() {
        page.remove("revision");
        page.remove("history");
    }
    value
}

#[test]
fn opening_with_book_override_exposes_and_persists_mode() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = pdf_fixture(dir.path(), FixtureKind::BookProse);
    let mut session = open_pdf(&pdf, Some(DetectionMode::Book));
    let meta_value = wait_ready(&mut session);
    assert_eq!(meta_value["settings"]["detection_mode"], "book");

    let bundle = dir.path().join("saved.S2E");
    let body = json!({ "bundle": bundle }).to_string();
    let response = session
        .editor_mut()
        .respond("POST", "/api/save", body.as_bytes());
    assert_eq!(response.status, 200);
    let (_pdf_bytes, saved) = read_bundle(&bundle).unwrap();
    assert_eq!(saved.settings.detection_mode, DetectionMode::Book);
    assert_eq!(json!(saved.settings.detection_mode), "book");

    let mut reopened = open_bundle(&bundle);
    let meta_value = meta(&mut reopened);
    assert_eq!(meta_value["settings"]["detection_mode"], "book");
}

#[test]
fn settings_accept_detection_mode_and_reject_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = pdf_fixture(dir.path(), FixtureKind::BookProse);
    let mut session = open_pdf(&pdf, None);
    wait_ready(&mut session);
    let before = page_snapshot(&mut session, 0);

    let response =
        session
            .editor_mut()
            .respond("PUT", "/api/settings", br#"{"detection_mode":"music"}"#);
    assert_eq!(response.status, 200);
    let value: Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(value["settings"]["detection_mode"], "music");
    assert_eq!(meta(&mut session)["settings"]["detection_mode"], "music");
    assert_eq!(page_snapshot(&mut session, 0), before);

    let response =
        session
            .editor_mut()
            .respond("PUT", "/api/settings", br#"{"detection_mode":"vinyl"}"#);
    assert_eq!(response.status, 400);
    assert_eq!(meta(&mut session)["settings"]["detection_mode"], "music");
}

#[test]
fn finished_detection_replaces_mode_and_broadcasts_meta_change() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = pdf_fixture(dir.path(), FixtureKind::BookProse);
    let mut session = open_pdf(&pdf, None);
    let meta_value = wait_ready(&mut session);
    assert_eq!(meta_value["settings"]["detection_mode"], "book");
    let events = session.editor_mut().take_events();
    assert!(
        events.iter().any(|event| event["type"] == "meta-changed"),
        "{events:?}"
    );

    let response =
        session
            .editor_mut()
            .respond("PUT", "/api/settings", br#"{"detection_mode":"music"}"#);
    assert_eq!(response.status, 200);
    let _ = session.editor_mut().take_events();

    let response = session.editor_mut().respond("POST", "/api/detect", &[]);
    assert_eq!(response.status, 200);
    let meta_value = wait_ready(&mut session);
    assert_eq!(meta_value["settings"]["detection_mode"], "music");
    let events = session.editor_mut().take_events();
    assert!(
        events.iter().any(|event| event["type"] == "meta-changed"),
        "{events:?}"
    );
}

#[test]
fn book_preview_renders_heading_and_code_semantically() {
    let dir = tempfile::tempdir().unwrap();
    let source = build_styled_fixture(&[
        StyledRun::new("1.7.4 Files", 40.0, 80.0, 16.0, "hebo"),
        StyledRun::new("if (a < b) {", 40.0, 160.0, 10.0, "cour"),
        StyledRun::new("    run(task);", 40.0, 174.0, 10.0, "cour"),
        StyledRun::new("}", 40.0, 188.0, 10.0, "cour"),
        StyledRun::new(
            "Pages hold text blocks arranged in reading order",
            40.0,
            400.0,
            11.0,
            "helv",
        ),
        StyledRun::new(
            "Headings and listings are classified from geometry",
            40.0,
            418.0,
            11.0,
            "helv",
        ),
    ]);
    let pdf = dir.path().join("book.pdf");
    std::fs::copy(source.path(), &pdf).unwrap();
    let mut session = open_pdf(&pdf, Some(DetectionMode::Book));
    wait_ready(&mut session);
    let response = session
        .editor_mut()
        .respond("GET", "/api/page/0/preview", &[]);
    assert_eq!(response.status, 200);
    let xhtml = String::from_utf8_lossy(&response.body);
    assert!(xhtml.contains("<h2"), "{xhtml}");
    assert!(xhtml.contains("1.7.4 Files"), "{xhtml}");
    assert!(xhtml.contains("<pre"), "{xhtml}");
    assert!(xhtml.contains("<code"), "{xhtml}");
    assert!(xhtml.contains("if (a &lt; b) {"), "{xhtml}");
}

#[test]
fn page_json_exposes_text_repair_and_preserves_it_on_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let source = build_styled_fixture(&[StyledRun::new(
        "Shared libraries.Near the middle",
        40.0,
        100.0,
        11.0,
        "helv",
    )]);
    let pdf = dir.path().join("book.pdf");
    std::fs::copy(source.path(), &pdf).unwrap();
    let mut session = open_pdf(&pdf, Some(DetectionMode::Book));
    wait_ready(&mut session);

    let before = page_snapshot(&mut session, 0);
    let repair = before["text_repair"].clone();
    assert_eq!(repair["version"], 1);
    let blocks = repair["blocks"].as_array().expect("repair blocks");
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0]["original"], "Shared libraries.Near the middle");
    assert_eq!(blocks[0]["repaired"], "Shared libraries. Near the middle");
    assert_eq!(blocks[0]["rules"], json!(["missing_space"]));

    let bundle = dir.path().join("saved.S2E");
    let body = json!({ "bundle": bundle }).to_string();
    let response = session
        .editor_mut()
        .respond("POST", "/api/save", body.as_bytes());
    assert_eq!(response.status, 200);

    let mut reopened = open_bundle(&bundle);
    let after = page_snapshot(&mut reopened, 0);
    assert_eq!(after["text_repair"], repair);
}

#[test]
fn old_bundle_without_detection_mode_opens_as_auto() {
    let dir = tempfile::tempdir().unwrap();
    let pdf = pdf_fixture(dir.path(), FixtureKind::BookProse);
    let pdf_bytes = std::fs::read(&pdf).unwrap();
    let pdf_doc = PdfDoc::open(&pdf).unwrap();
    let doc = detect_pages(&pdf_doc, &Options::default(), None).unwrap();
    let project = Project {
        version: PROJECT_VERSION,
        doc,
        settings: Settings::default(),
        ui: Default::default(),
        series: None,
        translation: None,
    };
    let mut value = serde_json::to_value(&project).unwrap();
    value["settings"]
        .as_object_mut()
        .unwrap()
        .remove("detection_mode");
    assert!(value["settings"].get("detection_mode").is_none());

    let bundle = dir.path().join("old.S2E");
    {
        let file = std::fs::File::create(&bundle).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("manifest.json", options).unwrap();
        zip.write_all(
            serde_json::to_string(&json!({
                "format": "score2ebook-project",
                "version": 1
            }))
            .unwrap()
            .as_bytes(),
        )
        .unwrap();
        zip.start_file("source.pdf", options).unwrap();
        zip.write_all(&pdf_bytes).unwrap();
        zip.start_file("project.json", options).unwrap();
        zip.write_all(serde_json::to_string_pretty(&value).unwrap().as_bytes())
            .unwrap();
        zip.finish().unwrap();
    }

    let mut session = open_bundle(&bundle);
    let meta_value = meta(&mut session);
    assert_eq!(meta_value["settings"]["detection_mode"], "auto");
}
