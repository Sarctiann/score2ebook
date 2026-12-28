use std::path::{Path, PathBuf};

use score2ebook_core::bundle::write_bundle;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_core::project::{Project, PROJECT_VERSION};
use score2ebook_core::selection::PageSelection;
use score2ebook_ui::session::{Session, SessionRequest, SourceKind, Suggestions};

fn fixture_dir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn copy_fixture(dir: &Path, name: &str) -> PathBuf {
    let fixture = score2ebook_testkit::build_fixture(score2ebook_testkit::FixtureKind::WithChords);
    let path = dir.join(name);
    std::fs::copy(fixture.path(), &path).unwrap();
    path
}

fn copy_pages(dir: &Path, name: &str, count: usize) -> PathBuf {
    let fixture = score2ebook_testkit::build_pages(count);
    let path = dir.join(name);
    std::fs::copy(fixture.path(), &path).unwrap();
    path
}

fn wait_ready(session: &mut Session) -> serde_json::Value {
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

fn meta(session: &mut Session) -> serde_json::Value {
    let response = session.editor_mut().respond("GET", "/api/meta", &[]);
    assert_eq!(response.status, 200);
    serde_json::from_slice(&response.body).unwrap()
}

fn detected(pdf: &Path) -> Project {
    let doc = PdfDoc::open(pdf).unwrap();
    let document = detect_pages(&doc, &Options::default(), None).unwrap();
    Project {
        version: PROJECT_VERSION,
        doc: document,
        settings: Default::default(),
        ui: Default::default(),
        series: None,
        translation: None,
    }
}

#[test]
fn suggestions_follow_the_source() {
    let dir = fixture_dir();
    let pdf = copy_fixture(dir.path(), "BOOK.PDF");
    let s = Suggestions::for_source(&pdf).unwrap();
    assert_eq!(s.kind, SourceKind::Pdf);
    assert_eq!(s.pages, Some(1));

    let bundle = dir.path().join("book.s2e");
    write_bundle(&bundle, &std::fs::read(&pdf).unwrap(), &detected(&pdf)).unwrap();
    let s = Suggestions::for_source(&bundle).unwrap();
    assert_eq!(s.kind, SourceKind::Bundle);
    assert_eq!(s.pages, None);
}

#[test]
fn a_pdf_session_can_start_without_paths() {
    let dir = fixture_dir();
    let pdf = copy_fixture(dir.path(), "BOOK.PDF");
    let mut session = Session::open(SessionRequest {
        source: pdf,
        pages: None,
        project: None,
        output: None,
        overrides: Default::default(),
    })
    .unwrap();
    let meta = meta(&mut session);
    assert!(meta["project"].is_null());
    assert!(meta["output"].is_null());
    assert!(!meta["pages"].as_array().unwrap().is_empty());
}

#[test]
fn a_session_without_paths_can_save_and_export_later() {
    let dir = fixture_dir();
    let pdf = copy_fixture(dir.path(), "book.pdf");
    let mut session = Session::open(SessionRequest {
        source: pdf,
        pages: None,
        project: None,
        output: None,
        overrides: Default::default(),
    })
    .unwrap();
    wait_ready(&mut session);

    let project = dir.path().join("book.score2ebook.json");
    let body = serde_json::json!({ "project": project }).to_string();
    let saved = session
        .editor_mut()
        .respond("POST", "/api/save", body.as_bytes());
    assert_eq!(saved.status, 200);
    assert!(project.exists());

    let output = dir.path().join("book.epub");
    let body = serde_json::json!({ "output": output }).to_string();
    let exported = session
        .editor_mut()
        .respond("POST", "/api/export", body.as_bytes());
    assert_eq!(exported.status, 200);
    assert!(output.exists());
}

#[test]
fn a_page_selection_limits_detection() {
    let dir = fixture_dir();
    let pdf = copy_pages(dir.path(), "book.pdf", 2);
    let mut session = Session::open(SessionRequest {
        source: pdf,
        pages: Some("1".to_owned()),
        project: None,
        output: Some(dir.path().join("out.epub")),
        overrides: Default::default(),
    })
    .unwrap();
    let meta = meta(&mut session);
    assert_eq!(meta["pages"].as_array().unwrap().len(), 1);
}

#[test]
fn an_out_of_range_page_selection_is_rejected() {
    let dir = fixture_dir();
    let pdf = copy_fixture(dir.path(), "book.pdf");
    let err = Session::open(SessionRequest {
        source: pdf,
        pages: Some("2".to_owned()),
        project: None,
        output: Some(dir.path().join("out.epub")),
        overrides: Default::default(),
    })
    .err()
    .unwrap();
    assert!(format!("{err:#}").contains("2"));
}

#[test]
fn an_existing_project_wins_over_the_page_selection() {
    let dir = fixture_dir();
    let pdf = copy_pages(dir.path(), "book.pdf", 2);
    let project_path = dir.path().join("saved.S2E");
    write_bundle(
        &project_path,
        &std::fs::read(&pdf).unwrap(),
        &detected(&pdf),
    )
    .unwrap();
    let mut session = Session::open(SessionRequest {
        source: pdf,
        pages: Some("1".to_owned()),
        project: Some(project_path),
        output: Some(dir.path().join("out.epub")),
        overrides: Default::default(),
    })
    .unwrap();
    assert_eq!(meta(&mut session)["pages"].as_array().unwrap().len(), 2);
}

#[test]
fn a_json_project_is_rejected() {
    let dir = fixture_dir();
    let pdf = copy_fixture(dir.path(), "book.pdf");
    let project = dir.path().join("book.json");
    detected(&pdf).save(&project).unwrap();
    let err = Session::open(SessionRequest {
        source: pdf,
        pages: None,
        project: Some(project),
        output: None,
        overrides: Default::default(),
    })
    .err()
    .unwrap();
    assert!(format!("{err:#}").contains(".S2E"));
}

#[test]
fn view_state_survives_reopening_but_unsaved_text_does_not() {
    let dir = fixture_dir();
    let recent = dir.path().join("recent.json");
    let pdf = copy_pages(dir.path(), "book.pdf", 2);
    let bundle = dir.path().join("book.S2E");
    write_bundle(&bundle, &std::fs::read(&pdf).unwrap(), &detected(&pdf)).unwrap();

    let mut state = score2ebook_core::recent::RecentState::default();
    state.remember(&bundle);
    state.save_at(&recent).unwrap();

    let request = |source: &Path| SessionRequest {
        source: source.to_path_buf(),
        pages: None,
        project: None,
        output: None,
        overrides: Default::default(),
    };

    let mut session = Session::open_with_recent(request(&bundle), Some(recent.clone())).unwrap();
    let page: serde_json::Value =
        serde_json::from_slice(&session.editor_mut().respond("GET", "/api/page/1", &[]).body)
            .unwrap();
    let original = page["text"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| block["text"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();

    let body = br#"{"preset":"10","orientation":"landscape","fit":false,"mode":"preview","current_page":1}"#;
    assert_eq!(
        session.editor_mut().respond("PUT", "/api/ui", body).status,
        200
    );

    let mut edited = original.clone();
    edited[0] = "texto sin guardar".to_owned();
    assert_eq!(
        session
            .editor_mut()
            .respond(
                "PUT",
                "/api/page/1/text",
                serde_json::to_string(&edited).unwrap().as_bytes(),
            )
            .status,
        200
    );

    drop(session);

    let mut session = Session::open_with_recent(request(&bundle), Some(recent)).unwrap();
    let meta = meta(&mut session);
    assert_eq!(meta["ui"]["preset"], "10");
    assert_eq!(meta["ui"]["orientation"], "landscape");
    assert_eq!(meta["ui"]["fit"], false);
    assert_eq!(meta["ui"]["mode"], "preview");
    assert_eq!(meta["ui"]["current_page"], 1);

    let page: serde_json::Value =
        serde_json::from_slice(&session.editor_mut().respond("GET", "/api/page/1", &[]).body)
            .unwrap();
    let reopened = page["text"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| block["text"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(reopened, original);
}

#[test]
fn an_old_bundle_ui_is_adopted_once_when_the_global_state_is_empty() {
    let dir = fixture_dir();
    let recent = dir.path().join("recent.json");
    let pdf = copy_pages(dir.path(), "book.pdf", 2);
    let bundle = dir.path().join("book.S2E");
    let mut project = detected(&pdf);
    project.ui.preset = Some("10".to_owned());
    project.ui.mode = Some("preview".to_owned());
    write_bundle(&bundle, &std::fs::read(&pdf).unwrap(), &project).unwrap();

    let mut state = score2ebook_core::recent::RecentState::default();
    state.remember(&bundle);
    state.save_at(&recent).unwrap();

    let request = |source: &Path| SessionRequest {
        source: source.to_path_buf(),
        pages: None,
        project: None,
        output: None,
        overrides: Default::default(),
    };

    let mut session = Session::open_with_recent(request(&bundle), Some(recent.clone())).unwrap();
    let meta_value = meta(&mut session);
    assert_eq!(meta_value["ui"]["preset"], "10");
    assert_eq!(meta_value["ui"]["mode"], "preview");

    let body = br#"{"preset":"6","mode":"edit"}"#;
    assert_eq!(
        session.editor_mut().respond("PUT", "/api/ui", body).status,
        200
    );
    drop(session);

    let mut session = Session::open_with_recent(request(&bundle), Some(recent)).unwrap();
    let meta_value = meta(&mut session);
    assert_eq!(meta_value["ui"]["preset"], "6");
    assert_eq!(meta_value["ui"]["mode"], "edit");
}

#[test]
fn a_bundle_session_serves_and_rewrites_the_stored_project() {
    let dir = fixture_dir();
    let pdf = copy_fixture(dir.path(), "book.pdf");
    let bundle = dir.path().join("book.S2E");
    write_bundle(&bundle, &std::fs::read(&pdf).unwrap(), &detected(&pdf)).unwrap();
    let mut session = Session::open(SessionRequest {
        source: bundle.clone(),
        pages: None,
        project: None,
        output: Some(dir.path().join("out.epub")),
        overrides: Default::default(),
    })
    .unwrap();
    let meta = meta(&mut session);
    assert_eq!(meta["bundle"], bundle.display().to_string());
    assert!(meta["project"].as_str().unwrap().ends_with("project.json"));
    let saved = session.editor_mut().respond("POST", "/api/save", &[]);
    assert_eq!(saved.status, 200);
    assert!(score2ebook_core::bundle::read_bundle(&bundle).is_ok());
}

#[test]
fn a_bundle_rejects_pages_and_project() {
    let dir = fixture_dir();
    let pdf = copy_fixture(dir.path(), "book.pdf");
    let bundle = dir.path().join("book.S2E");
    write_bundle(&bundle, &std::fs::read(&pdf).unwrap(), &detected(&pdf)).unwrap();
    let err = Session::open(SessionRequest {
        source: bundle.clone(),
        pages: Some("1".to_owned()),
        project: None,
        output: Some(dir.path().join("out.epub")),
        overrides: Default::default(),
    })
    .err()
    .unwrap();
    assert!(format!("{err:#}").contains("--pages"));

    let err = Session::open(SessionRequest {
        source: bundle,
        pages: None,
        project: Some(dir.path().join("x.json")),
        output: Some(dir.path().join("out.epub")),
        overrides: Default::default(),
    })
    .err()
    .unwrap();
    assert!(format!("{err:#}").contains("--project"));
}

#[test]
fn output_without_an_extension_becomes_epub() {
    let dir = fixture_dir();
    let pdf = copy_fixture(dir.path(), "book.pdf");
    let mut session = Session::open(SessionRequest {
        source: pdf,
        pages: None,
        project: None,
        output: Some(dir.path().join("book")),
        overrides: Default::default(),
    })
    .unwrap();
    assert_eq!(
        meta(&mut session)["output"],
        dir.path().join("book.epub").display().to_string()
    );
}

#[test]
fn an_unknown_output_extension_is_rejected() {
    let dir = fixture_dir();
    let pdf = copy_fixture(dir.path(), "book.pdf");
    let err = Session::open(SessionRequest {
        source: pdf,
        pages: None,
        project: None,
        output: Some(dir.path().join("book.txt")),
        overrides: Default::default(),
    })
    .err()
    .unwrap();
    assert!(format!("{err:#}").contains(".epub"));
}

#[test]
fn a_missing_source_and_an_unknown_extension_are_rejected() {
    let dir = fixture_dir();
    assert!(Session::open(SessionRequest {
        source: dir.path().join("missing.pdf"),
        pages: None,
        project: None,
        output: Some(dir.path().join("out.epub")),
        overrides: Default::default(),
    })
    .is_err());
    assert!(Session::open(SessionRequest {
        source: dir.path().join("book.txt"),
        pages: None,
        project: None,
        output: Some(dir.path().join("out.epub")),
        overrides: Default::default(),
    })
    .is_err());
}

#[test]
fn a_corrupt_project_is_rejected() {
    let dir = fixture_dir();
    let pdf = copy_fixture(dir.path(), "book.pdf");
    let project = dir.path().join("bad.json");
    std::fs::write(&project, b"{not json").unwrap();
    assert!(Session::open(SessionRequest {
        source: pdf,
        pages: None,
        project: Some(project),
        output: Some(dir.path().join("out.epub")),
        overrides: Default::default(),
    })
    .is_err());
}

#[test]
fn a_corrupt_bundle_is_rejected() {
    let dir = fixture_dir();
    let bundle = dir.path().join("bad.S2E");
    std::fs::write(&bundle, b"not a zip").unwrap();
    assert!(Session::open(SessionRequest {
        source: bundle,
        pages: None,
        project: None,
        output: Some(dir.path().join("out.epub")),
        overrides: Default::default(),
    })
    .is_err());
}

#[test]
fn the_session_opens_with_a_progress_and_finishes_in_the_background() {
    let dir = fixture_dir();
    let pdf = copy_pages(dir.path(), "book.pdf", 2);
    let mut session = Session::open(SessionRequest {
        source: pdf,
        pages: None,
        project: None,
        output: None,
        overrides: Default::default(),
    })
    .unwrap();

    let progress = meta(&mut session)["progress"].clone();
    assert!(
        progress["state"] == "detecting" || progress["state"] == "ready",
        "{progress}"
    );
    assert_eq!(progress["total"], 2);

    let meta = wait_ready(&mut session);
    assert_eq!(meta["progress"]["done"], 2);
    assert!(
        meta["source"].as_str().unwrap().ends_with("book.pdf"),
        "{}",
        meta["source"]
    );
    assert_eq!(session.editor_mut().respond("GET", "/api/page/0", &[]).status, 200);
    assert_eq!(session.editor_mut().respond("GET", "/api/page/1", &[]).status, 200);
}

#[test]
fn re_detecting_a_bundle_keeps_its_page_range() {
    let dir = fixture_dir();
    let pdf = copy_pages(dir.path(), "book.pdf", 2);
    let doc = PdfDoc::open(&pdf).unwrap();
    let selection = PageSelection::parse("1").unwrap();
    let document = detect_pages(&doc, &Options::default(), Some(&selection)).unwrap();
    let project = Project {
        version: PROJECT_VERSION,
        doc: document,
        settings: Default::default(),
        ui: Default::default(),
        series: None,
        translation: None,
    };
    let bundle = dir.path().join("book.s2e");
    write_bundle(&bundle, &std::fs::read(&pdf).unwrap(), &project).unwrap();

    let mut session = Session::open(SessionRequest {
        source: bundle,
        pages: None,
        project: None,
        output: None,
        overrides: Default::default(),
    })
    .unwrap();

    let response = session.editor_mut().respond("POST", "/api/detect", &[]);
    assert_eq!(response.status, 200);
    let mut value: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(value["pages"].as_array().unwrap().len(), 1);
    assert_eq!(value["progress"]["state"], "detecting");

    for _ in 0..500 {
        value = meta(&mut session);
        if value["progress"]["state"] != "detecting" {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(value["progress"]["state"], "ready");
    assert_eq!(value["pages"].as_array().unwrap().len(), 1);
    assert_eq!(
        session.editor_mut().respond("GET", "/api/page/0", &[]).status,
        200
    );
}
