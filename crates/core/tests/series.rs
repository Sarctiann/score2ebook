use std::io::{Cursor, Read, Write};

use score2ebook_core::bundle::{read_bundle_bytes, write_bundle_bytes};
use score2ebook_core::model::*;
use score2ebook_core::project::{
    is_language_tag, Project, Settings, TranslationInfo, TranslationStatus, UiSettings,
    PROJECT_VERSION,
};
use score2ebook_core::series::{
    series_id_for, sha256_hex, PageRange, SeriesInfo, SeriesSource, TrailingSection,
};

fn synthetic_project() -> Project {
    Project {
        version: PROJECT_VERSION,
        doc: Document {
            source: "book.pdf".to_owned(),
            meta: Meta {
                title: "Synthetic".to_owned(),
                author: None,
            },
            pages: vec![Page {
                index: 0,
                size: (595.0, 842.0),
                kind: PageKind::Vector,
                columns: Vec::new(),
                text: vec![TextBlock {
                    id: 1,
                    rect: Rect::new(40.0, 60.0, 200.0, 72.0),
                    text: "<<traducción>> Synthetic text".to_owned(),
                    kind: BlockKind::Prose,
                    translation: Some(TextTranslation {
                        language: "en".to_owned(),
                        added: true,
                        source_block: Some(3),
                    }),
                }],
                systems: Vec::new(),
                regions: Vec::new(),
                absorbed_blocks: 0,
                absorbed: Vec::new(),
                skew_deg: 0.0,
                findings: Vec::new(),
                review: ReviewStatus::Pending,
                flow: None,
                translation: Some(PageTranslation {
                    status: PageTranslationStatus::Translated,
                    updated_at: 42,
                }),
                text_repair: None,
            }],
            chapters: vec![ChapterMark {
                page: 0,
                title: "Chapter".to_owned(),
            }],
        },
        settings: Settings::default(),
        ui: UiSettings::default(),
        series: Some(SeriesInfo {
            id: "s2e-4f2a9c1d8b7e6a50".to_owned(),
            index: 1,
            total: Some(3),
            parent_bundle: "book.S2E".to_owned(),
            previous_bundle: None,
            source: SeriesSource {
                sha256: "4f2a9c1d8b7e6a50".to_owned(),
                byte_size: 1234567,
                total_pages: 537,
            },
            first_page: 0,
            last_page: 99,
            overlap_previous: None,
            overlap_next: Some(PageRange {
                first_page: 0,
                last_page: 99,
            }),
            trailing_section: Some(TrailingSection {
                page: 0,
                title: Some("Chapter".to_owned()),
                incomplete: true,
            }),
            language: "es".to_owned(),
            created_at: 100,
            updated_at: 200,
        }),
        translation: Some(TranslationInfo {
            source_language: "es".to_owned(),
            target_language: "en".to_owned(),
            source_bundle: Some("book-slice-01.S2E".to_owned()),
            status: TranslationStatus::Complete,
            updated_at: 300,
        }),
    }
}

#[test]
fn sha256_hex_matches_known_vector_and_is_lowercase() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(sha256_hex(b"abc"), sha256_hex(b"abc").to_lowercase());
}

#[test]
fn series_id_uses_the_first_sixteen_hex_characters() {
    let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert_eq!(series_id_for(hash), "s2e-ba7816bf8f01cfea");
}

#[test]
fn bundle_round_trip_preserves_series_and_translation_with_unchanged_manifest() {
    let project = synthetic_project();
    let pdf = b"%PDF-1.4 synthetic";
    let bytes = write_bundle_bytes(pdf, &project).unwrap();

    let (back_pdf, back_project) = read_bundle_bytes(&bytes).unwrap();
    assert_eq!(back_pdf, pdf);
    assert_eq!(back_project, project);

    let mut zip = zip::ZipArchive::new(Cursor::new(&bytes)).unwrap();
    let mut manifest = String::new();
    zip.by_name("manifest.json")
        .unwrap()
        .read_to_string(&mut manifest)
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    assert_eq!(value.as_object().unwrap().len(), 2);
    assert_eq!(value["format"], "score2ebook-project");
    assert_eq!(value["version"], 1);
}

#[test]
fn old_project_json_without_new_fields_loads_with_none() {
    let raw = br#"{
        "version": 1,
        "doc": {
            "source": "book.pdf",
            "meta": {"title": "T", "author": null},
            "pages": [{
                "index": 0,
                "size": [595.0, 842.0],
                "kind": "vector",
                "columns": [],
                "text": [{
                    "id": 1,
                    "rect": {"x0": 0, "y0": 0, "x1": 10, "y1": 10},
                    "text": "hello",
                    "kind": "prose"
                }],
                "systems": [],
                "regions": [],
                "absorbed_blocks": 0
            }]
        }
    }"#;
    let project = Project::from_bytes(raw).unwrap();
    assert!(project.series.is_none());
    assert!(project.translation.is_none());
    assert!(project.doc.pages[0].translation.is_none());
    assert!(project.doc.pages[0].text[0].translation.is_none());
}

#[test]
fn old_bundle_zip_with_version_one_manifest_still_loads() {
    let mut out = Vec::new();
    {
        let mut zip = zip::ZipWriter::new(Cursor::new(&mut out));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("manifest.json", options).unwrap();
        zip.write_all(br#"{"format":"score2ebook-project","version":1}"#)
            .unwrap();
        zip.start_file("source.pdf", options).unwrap();
        zip.write_all(b"%PDF-1.4 old").unwrap();
        zip.start_file("project.json", options).unwrap();
        zip.write_all(
            br#"{
                "version": 1,
                "doc": {
                    "source": "book.pdf",
                    "meta": {"title": "T", "author": null},
                    "pages": []
                }
            }"#,
        )
        .unwrap();
        zip.finish().unwrap();
    }

    let (pdf, project) = read_bundle_bytes(&out).unwrap();
    assert_eq!(pdf, b"%PDF-1.4 old");
    assert!(project.series.is_none());
    assert!(project.translation.is_none());
}

#[test]
fn language_tags_accept_bcp47_shapes_and_reject_others() {
    for tag in ["es", "en", "pt-BR", "zh-Hant", "es-419"] {
        assert!(is_language_tag(tag), "{tag}");
    }
    for tag in ["", "e", "spanish", "ES", "es_ES", "es-", "-es"] {
        assert!(!is_language_tag(tag), "{tag}");
    }
}
