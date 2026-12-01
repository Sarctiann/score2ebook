use std::io::Read;
use std::path::{Path, PathBuf};

use score2ebook_core::epub::{write_epub, Chapter, ChapterItem, EpubBook};
use score2ebook_core::pdf::Gray8;
use score2ebook_core::render::encode_png;
use zip::ZipArchive;

fn sample_png() -> Vec<u8> {
    encode_png(&Gray8 {
        width: 2,
        height: 2,
        data: vec![0, 255, 255, 0],
    })
    .unwrap()
}

fn write_sample_epub() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.epub");

    let book = EpubBook {
        title: "Synthetic".to_owned(),
        author: Some("Test".to_owned()),
        chapters: vec![
            Chapter {
                title: "One".to_owned(),
                items: vec![
                    ChapterItem::Heading("One".to_owned()),
                    // A private-use glyph from a music font must not survive.
                    ChapterItem::Paragraph("Cifrado \u{E0A2} listo".to_owned()),
                    ChapterItem::Paragraph("a < b & c".to_owned()),
                    ChapterItem::Caption("Ejemplo 3-31".to_owned()),
                    ChapterItem::Image {
                        id: "r1".to_owned(),
                        png: sample_png(),
                        alt: "Sistema musical".to_owned(),
                    },
                ],
            },
            Chapter {
                title: "Two".to_owned(),
                items: vec![ChapterItem::Paragraph("Segundo".to_owned())],
            },
        ],
    };

    write_epub(&book, &path).unwrap();
    (dir, path)
}

fn entry_names(path: &Path) -> Vec<String> {
    let file = std::fs::File::open(path).unwrap();
    let mut zip = ZipArchive::new(file).unwrap();
    (0..zip.len())
        .map(|index| zip.by_index(index).unwrap().name().to_owned())
        .collect()
}

fn read_entry(path: &Path, name: &str) -> String {
    let file = std::fs::File::open(path).unwrap();
    let mut zip = ZipArchive::new(file).unwrap();
    let mut entry = zip.by_name(name).unwrap();
    let mut text = String::new();
    entry.read_to_string(&mut text).unwrap();
    text
}

#[test]
fn epub_contains_mimetype_first_and_uncompressed() {
    let (_dir, path) = write_sample_epub();
    let file = std::fs::File::open(&path).unwrap();
    let mut zip = ZipArchive::new(file).unwrap();
    assert_eq!(zip.by_index(0).unwrap().name(), "mimetype");
    assert_eq!(
        zip.by_index(0).unwrap().compression(),
        zip::CompressionMethod::Stored
    );
}

#[test]
fn epub_declares_nav_opf_and_one_xhtml_per_chapter() {
    let (_dir, path) = write_sample_epub();
    let names = entry_names(&path);
    assert!(names.contains(&"OEBPS/content.opf".to_owned()));
    assert!(names.contains(&"OEBPS/nav.xhtml".to_owned()));
    assert_eq!(
        names
            .iter()
            .filter(|name| name.starts_with("OEBPS/text/ch"))
            .count(),
        2
    );
}

#[test]
fn images_are_referenced_from_xhtml_and_present() {
    let (_dir, path) = write_sample_epub();
    let names = entry_names(&path);
    let ch1 = read_entry(&path, "OEBPS/text/ch1.xhtml");
    assert!(ch1.contains("img/"));
    assert!(names
        .iter()
        .any(|name| name.starts_with("OEBPS/img/") && name.ends_with(".png")));
}

#[test]
fn opf_declares_dcterms_modified() {
    let (_dir, path) = write_sample_epub();
    let opf = read_entry(&path, "OEBPS/content.opf");
    assert!(opf.contains("dcterms:modified"), "{opf}");
}

#[test]
fn no_private_use_characters_leak_into_text() {
    let (_dir, path) = write_sample_epub();
    for name in entry_names(&path)
        .iter()
        .filter(|name| name.ends_with(".xhtml"))
    {
        let html = read_entry(&path, name);
        assert!(
            !html
                .chars()
                .any(|c| ('\u{E000}'..='\u{F8FF}').contains(&c)),
            "{name} leaked a private-use glyph"
        );
    }
}

#[test]
fn text_is_html_escaped() {
    let (_dir, path) = write_sample_epub();
    let ch1 = read_entry(&path, "OEBPS/text/ch1.xhtml");
    assert!(ch1.contains("a &lt; b &amp; c"), "{ch1}");
    assert!(!ch1.contains("a < b & c"));
}
