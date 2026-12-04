use std::path::{Path, PathBuf};

use score2ebook_core::bundle::write_bundle;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_core::project::{Project, PROJECT_VERSION};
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
    }
}

#[test]
fn suggestions_follow_the_source() {
    let dir = fixture_dir();
    let pdf = copy_fixture(dir.path(), "BOOK.PDF");
    let s = Suggestions::for_source(&pdf).unwrap();
    assert_eq!(s.kind, SourceKind::Pdf);
    assert_eq!(s.project, Some(pdf.with_extension("score2ebook.json")));
    assert_eq!(s.output, pdf.with_extension("epub"));
    assert_eq!(s.pages, Some(1));

    let bundle = dir.path().join("book.s2e");
    write_bundle(&bundle, &std::fs::read(&pdf).unwrap(), &detected(&pdf)).unwrap();
    let s = Suggestions::for_source(&bundle).unwrap();
    assert_eq!(s.kind, SourceKind::Bundle);
    assert_eq!(s.project, None);
    assert_eq!(s.pages, None);
    assert_eq!(s.output, bundle.with_extension("epub"));
}

#[test]
fn a_pdf_session_derives_the_project_next_to_the_source() {
    let dir = fixture_dir();
    let pdf = copy_fixture(dir.path(), "BOOK.PDF");
    let output = dir.path().join("out.epub");
    let mut session = Session::open(SessionRequest {
        source: pdf.clone(),
        pages: None,
        project: None,
        output: output.clone(),
        overrides: Default::default(),
    })
    .unwrap();
    let meta = meta(&mut session);
    assert_eq!(
        meta["project"],
        pdf.with_extension("score2ebook.json").display().to_string()
    );
    assert_eq!(meta["output"], output.display().to_string());
    assert!(pdf.with_extension("score2ebook.json").exists());
    assert!(!meta["pages"].as_array().unwrap().is_empty());
}

#[test]
fn a_page_selection_limits_detection() {
    let dir = fixture_dir();
    let pdf = copy_pages(dir.path(), "book.pdf", 2);
    let mut session = Session::open(SessionRequest {
        source: pdf,
        pages: Some("1".to_owned()),
        project: None,
        output: dir.path().join("out.epub"),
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
        output: dir.path().join("out.epub"),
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
    let project_path = dir.path().join("saved.json");
    detected(&pdf).save(&project_path).unwrap();
    let mut session = Session::open(SessionRequest {
        source: pdf,
        pages: Some("1".to_owned()),
        project: Some(project_path),
        output: dir.path().join("out.epub"),
        overrides: Default::default(),
    })
    .unwrap();
    assert_eq!(meta(&mut session)["pages"].as_array().unwrap().len(), 2);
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
        output: dir.path().join("out.epub"),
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
        output: dir.path().join("out.epub"),
        overrides: Default::default(),
    })
    .err()
    .unwrap();
    assert!(format!("{err:#}").contains("--pages"));

    let err = Session::open(SessionRequest {
        source: bundle,
        pages: None,
        project: Some(dir.path().join("x.json")),
        output: dir.path().join("out.epub"),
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
        output: dir.path().join("book"),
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
        output: dir.path().join("book.txt"),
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
        output: dir.path().join("out.epub"),
        overrides: Default::default(),
    })
    .is_err());
    assert!(Session::open(SessionRequest {
        source: dir.path().join("book.txt"),
        pages: None,
        project: None,
        output: dir.path().join("out.epub"),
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
        output: dir.path().join("out.epub"),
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
        output: dir.path().join("out.epub"),
        overrides: Default::default(),
    })
    .is_err());
}
