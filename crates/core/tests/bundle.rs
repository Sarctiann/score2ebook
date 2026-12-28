use std::io::Write;

use score2ebook_core::bundle::{
    is_bundle, pdf_bytes, read_bundle, write_bundle, write_bundle_bytes,
};
use score2ebook_core::model::{Document, Meta};
use score2ebook_core::project::{Project, UiSettings, PROJECT_VERSION};

fn project() -> Project {
    Project {
        version: PROJECT_VERSION,
        doc: Document {
            source: "book.pdf".to_owned(),
            meta: Meta {
                title: "Synthetic".to_owned(),
                author: None,
            },
            pages: Vec::new(),
            chapters: Vec::new(),
        },
        settings: Default::default(),
        ui: UiSettings {
            preset: Some("7".to_owned()),
            orientation: Some("landscape".to_owned()),
            fit: Some(true),
            font_family: Some("sans-serif".to_owned()),
            font_size: Some(20),
            reading_theme: Some("dark".to_owned()),
            mode: Some("preview".to_owned()),
        },
        series: None,
        translation: None,
    }
}

#[test]
fn a_bundle_round_trips_the_pdf_and_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.S2E");
    write_bundle(&path, b"%PDF-1.4 synthetic", &project()).unwrap();

    let (pdf, back) = read_bundle(&path).unwrap();
    assert_eq!(pdf, b"%PDF-1.4 synthetic");
    assert_eq!(back, project());
}

#[test]
fn a_bundle_with_another_format_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.S2E");
    let file = std::fs::File::create(&path).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("manifest.json", options).unwrap();
    zip.write_all(br#"{"format":"other","version":1}"#).unwrap();
    zip.start_file("source.pdf", options).unwrap();
    zip.write_all(b"%PDF").unwrap();
    zip.start_file("project.json", options).unwrap();
    zip.write_all(br#"{"version":1,"doc":{}}"#).unwrap();
    zip.finish().unwrap();

    assert!(read_bundle(&path).is_err());
}

#[test]
fn pdf_bytes_borrows_a_pdf_untouched() {
    let bytes = b"%PDF-1.4 synthetic".to_vec();
    let source = pdf_bytes(&bytes).unwrap();
    assert!(matches!(source, std::borrow::Cow::Borrowed(_)));
    assert_eq!(source.as_ref(), &bytes[..]);
}

#[test]
fn pdf_bytes_extracts_the_pdf_from_a_bundle() {
    let bundle = write_bundle_bytes(b"%PDF-1.4 synthetic", &project()).unwrap();
    assert!(is_bundle(&bundle));
    assert_eq!(pdf_bytes(&bundle).unwrap().as_ref(), b"%PDF-1.4 synthetic");
}

#[test]
fn a_zip_that_is_not_a_bundle_is_not_a_pdf() {
    let mut out = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut out));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("book.pdf", options).unwrap();
        zip.write_all(b"%PDF-1.4 synthetic").unwrap();
        zip.finish().unwrap();
    }
    assert!(is_bundle(&out));
    assert!(pdf_bytes(&out).is_err());
}
