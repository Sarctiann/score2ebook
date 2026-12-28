use std::path::Path;

use score2ebook_core::model::*;
use score2ebook_core::project::{
    DetectionMode, Project, Settings, TranslationInfo, TranslationStatus, PROJECT_VERSION,
};

fn sample_document() -> Document {
    Document {
        source: "fixture.pdf".to_owned(),
        meta: Meta {
            title: "Synthetic".to_owned(),
            author: Some("Test".to_owned()),
        },
        pages: vec![Page {
            index: 0,
            size: (595.0, 842.0),
            kind: PageKind::Vector,
            columns: vec![Rect::new(40.0, 40.0, 555.0, 800.0)],
            text: vec![TextBlock {
                id: 0,
                rect: Rect::new(40.0, 60.0, 200.0, 72.0),
                text: "Prose".to_owned(),
                kind: BlockKind::Prose,
                translation: None,
            }],
            systems: vec![System {
                rect: Rect::new(40.0, 300.0, 440.0, 328.0),
                staves: vec![Staff {
                    ys: [300.0, 307.0, 314.0, 321.0, 328.0],
                    x0: 40.0,
                    x1: 440.0,
                }],
                angle_deg: 0.0,
            }],
            regions: vec![
                Region {
                    id: 1,
                    kind: RegionKind::Score,
                    rect: Rect::new(40.0, 290.0, 440.0, 340.0),
                    system_ids: vec![0],
                    caption: None,
                    source: RegionSource::Auto,
                    angle_deg: None,
                    math: None,
                },
                Region {
                    id: 2,
                    kind: RegionKind::Score,
                    rect: Rect::new(40.0, 400.0, 440.0, 450.0),
                    system_ids: vec![],
                    caption: Some("Ejemplo 3-31".to_owned()),
                    source: RegionSource::Edited,
                    angle_deg: None,
                    math: None,
                },
            ],
            absorbed_blocks: 0,
            absorbed: vec![],
            skew_deg: 0.0,
            findings: Vec::new(),
            review: score2ebook_core::model::ReviewStatus::Pending,
            flow: None,
            translation: None,
            text_repair: None,
        }],
        chapters: vec![ChapterMark {
            page: 0,
            title: "Chapter".to_owned(),
        }],
    }
}

fn project_path(dir: &Path) -> std::path::PathBuf {
    dir.join("book.score2ebook.json")
}

#[test]
fn a_region_without_kind_loads_as_a_score() {
    let json = r#"{
        "id": 3,
        "rect": {"x0": 1.0, "y0": 2.0, "x1": 3.0, "y1": 4.0},
        "system_ids": [],
        "caption": null,
        "source": "auto"
    }"#;
    let region: Region = serde_json::from_str(json).unwrap();
    assert_eq!(region.kind, RegionKind::Score);
}

#[test]
fn a_project_without_colour_mode_exports_grayscale() {
    let json = r#"{"target_width_px": 1400, "dpi": 300.0, "screen_px_height": 1872}"#;
    let settings: Settings = serde_json::from_str(json).unwrap();
    assert_eq!(settings.color_mode, ColorMode::Grayscale);
}

#[test]
fn round_trips_project_through_json() {
    let doc = sample_document();
    let dir = tempfile::tempdir().unwrap();
    let path = project_path(dir.path());
    Project {
        version: PROJECT_VERSION,
        doc,
        settings: Default::default(),
        ui: Default::default(),
        series: None,
        translation: None,
    }
    .save(&path)
    .unwrap();
    let back = Project::load(&path).unwrap();
    assert_eq!(back.version, 1);
    assert_eq!(back.doc.pages[0].regions.len(), 2);
    assert_eq!(
        back.doc.pages[0].regions[1].caption.as_deref(),
        Some("Ejemplo 3-31")
    );
    assert_eq!(
        back.doc.chapters,
        vec![ChapterMark {
            page: 0,
            title: "Chapter".to_owned(),
        }]
    );
}

#[test]
fn projects_without_chapters_load_with_no_marks() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.json");
    std::fs::write(
        &path,
        r#"{
          "version": 1,
          "doc": {
            "source": "",
            "meta": {"title": "T", "author": null},
            "pages": []
          }
        }"#,
    )
    .unwrap();

    let project = Project::load(&path).unwrap();
    assert!(project.doc.chapters.is_empty());
}

#[test]
fn a_project_without_skew_loads_with_zero() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.json");
    std::fs::write(
        &path,
        r#"{
          "version": 1,
          "doc": {
            "source": "",
            "meta": {"title": "T", "author": null},
            "pages": [{
              "index": 0,
              "size": [595.0, 842.0],
              "kind": "vector",
              "columns": [],
              "text": [],
              "systems": [],
              "regions": [],
              "absorbed_blocks": 0
            }]
          }
        }"#,
    )
    .unwrap();

    let project = Project::load(&path).unwrap();
    assert_eq!(project.doc.pages[0].skew_deg, 0.0);
    assert!(project.doc.pages[0].absorbed.is_empty());
}

#[test]
fn findings_and_review_status_round_trip_and_old_projects_default_them() {
    let mut doc = sample_document();
    doc.pages[0].findings.push(Finding {
        kind: FindingKind::PossibleFigure,
        detail: "2 candidates".to_owned(),
    });
    doc.pages[0].review = ReviewStatus::Visited;

    let dir = tempfile::tempdir().unwrap();
    let path = project_path(dir.path());
    Project {
        version: PROJECT_VERSION,
        doc,
        settings: Default::default(),
        ui: Default::default(),
        series: None,
        translation: None,
    }
    .save(&path)
    .unwrap();
    let back = Project::load(&path).unwrap();
    assert_eq!(back.doc.pages[0].findings.len(), 1);
    assert_eq!(back.doc.pages[0].review, ReviewStatus::Visited);

    let old = dir.path().join("old.json");
    std::fs::write(
        &old,
        r#"{
          "version": 1,
          "doc": {"source": "", "meta": {"title": "T", "author": null}, "pages": [{
            "index": 0, "size": [595.0, 842.0], "kind": "vector", "columns": [],
            "text": [], "systems": [], "regions": [], "absorbed_blocks": 0
          }]}
        }"#,
    )
    .unwrap();
    let old = Project::load(&old).unwrap();
    assert!(old.doc.pages[0].findings.is_empty());
    assert_eq!(old.doc.pages[0].review, ReviewStatus::Pending);
}

#[test]
fn settings_default_and_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.json");
    let mut project = Project {
        version: PROJECT_VERSION,
        doc: sample_document(),
        settings: Default::default(),
        ui: Default::default(),
        series: None,
        translation: None,
    };
    project.settings.target_width_px = 800;
    project.settings.dpi = 200.0;
    project.settings.screen_px_height = 1200;
    project.settings.detection_mode = DetectionMode::Book;
    project.save(&path).unwrap();

    let back = Project::load(&path).unwrap();
    assert_eq!(back.settings.target_width_px, 800);
    assert_eq!(back.settings.dpi, 200.0);
    assert_eq!(back.settings.screen_px_height, 1200);
    assert_eq!(back.settings.detection_mode, DetectionMode::Book);
    assert_eq!(back.settings.to_options().target_width_px, 800);
    assert_eq!(back.settings.to_options().detection_mode, DetectionMode::Book);
}

#[test]
fn old_settings_load_detection_mode_auto() {
    let settings: Settings =
        serde_json::from_str(r#"{"target_width_px": 1400, "language": "es"}"#).unwrap();
    assert_eq!(settings.detection_mode, DetectionMode::Auto);
}

#[test]
fn rejects_unknown_project_version() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.json");
    std::fs::write(&path, r#"{"version": 99, "doc": {}}"#).unwrap();
    assert!(Project::load(&path).is_err());
}

#[test]
fn rect_union_and_intersection_are_inclusive() {
    let a = Rect::new(0.0, 0.0, 10.0, 10.0);
    let b = Rect::new(5.0, 5.0, 20.0, 20.0);
    assert_eq!(a.union(&b), Rect::new(0.0, 0.0, 20.0, 20.0));
    assert!(a.intersects(&b));
}

#[test]
fn rect_centre_expand_and_area() {
    let r = Rect::new(10.0, 20.0, 30.0, 60.0);
    assert_eq!(r.centre(), (20.0, 40.0));
    assert_eq!(r.area(), 800.0);
    assert_eq!(r.expand(5.0, 2.0), Rect::new(5.0, 18.0, 35.0, 62.0));
}

#[test]
fn preferences_round_trip_and_fall_back_to_defaults() {
    use score2ebook_core::project::{load_settings, save_settings};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested").join("settings.json");
    assert_eq!(load_settings(&path), Settings::default());

    let settings = Settings {
        target_width_px: 1200,
        text: score2ebook_core::project::TextStyle {
            h2: score2ebook_core::project::TextStyleEntry {
                bold: false,
                ..Default::default()
            },
            divider: score2ebook_core::project::DividerStyle {
                weight: 2.5,
                ..Default::default()
            },
            ..Default::default()
        },
        ..Default::default()
    };
    save_settings(&path, &settings).unwrap();
    assert_eq!(load_settings(&path), settings);
}

#[test]
fn old_projects_get_unique_block_ids_on_load() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.json");
    std::fs::write(
        &path,
        r#"{
          "version": 1,
          "doc": {
            "source": "", "meta": {"title": "T", "author": null},
            "pages": [{
              "index": 0, "size": [595.0, 842.0], "kind": "vector",
              "columns": [], "systems": [], "regions": [], "absorbed_blocks": 0,
              "text": [
                {"rect": {"x0":0,"y0":0,"x1":10,"y1":10}, "text": "a", "kind": "prose"},
                {"rect": {"x0":0,"y0":20,"x1":10,"y1":30}, "text": "b", "kind": "prose"}
              ]
            }]
          }
        }"#,
    )
    .unwrap();

    let project = Project::load(&path).unwrap();
    let ids: Vec<u32> = project.doc.pages[0].text.iter().map(|b| b.id).collect();
    assert!(ids.iter().all(|id| *id > 0), "{ids:?}");
    assert_ne!(ids[0], ids[1]);
}

#[test]
fn a_page_flow_round_trips_and_old_projects_default_to_none() {
    let mut doc = sample_document();
    doc.pages[0].flow = Some(vec![
        FlowRef::Text { block: 1 },
        FlowRef::Region { region: 2 },
    ]);
    let dir = tempfile::tempdir().unwrap();
    let path = project_path(dir.path());
    Project {
        version: PROJECT_VERSION,
        doc,
        settings: Default::default(),
        ui: Default::default(),
        series: None,
        translation: None,
    }
    .save(&path)
    .unwrap();
    let back = Project::load(&path).unwrap();
    assert_eq!(back.doc.pages[0].flow.as_ref().unwrap().len(), 2);

    let old = dir.path().join("old.json");
    std::fs::write(
        &old,
        r#"{
          "version": 1,
          "doc": {"source": "", "meta": {"title": "T", "author": null}, "pages": [{
            "index": 0, "size": [595.0, 842.0], "kind": "vector", "columns": [],
            "text": [], "systems": [], "regions": [], "absorbed_blocks": 0
          }]}
        }"#,
    )
    .unwrap();
    assert!(Project::load(&old).unwrap().doc.pages[0].flow.is_none());
}

#[test]
fn fill_metadata_uses_the_source_only_when_empty() {
    let mut doc = Document {
        source: String::new(),
        meta: Meta {
            title: String::new(),
            author: None,
        },
        pages: Vec::new(),
        chapters: Vec::new(),
    };
    score2ebook_core::project::fill_metadata(&mut doc, Path::new("/books/teoría.pdf"));
    assert_eq!(doc.source, "/books/teoría.pdf");
    assert_eq!(doc.meta.title, "teoría");

    let mut kept = doc.clone();
    score2ebook_core::project::fill_metadata(&mut kept, Path::new("/other.pdf"));
    assert_eq!(kept.source, "/books/teoría.pdf");
    assert_eq!(kept.meta.title, "teoría");
}

#[test]
fn a_settings_file_without_a_language_gets_the_spanish_default() {
    let settings: Settings = serde_json::from_str(r#"{"target_width_px":1400}"#).unwrap();
    assert_eq!(settings.language, "es");
}

#[test]
fn ui_mode_round_trips_and_empty_detection_works() {
    use score2ebook_core::project::UiSettings;

    let ui = UiSettings {
        mode: Some("preview".to_owned()),
        ..Default::default()
    };
    let json = serde_json::to_string(&ui).unwrap();
    let back: UiSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(back.mode.as_deref(), Some("preview"));
    assert!(!back.is_empty());
    assert!(UiSettings::default().is_empty());
}

#[test]
fn project_version_stays_one() {
    assert_eq!(PROJECT_VERSION, 1);
}

#[test]
fn page_and_block_translation_flags_round_trip_through_json() {
    let mut doc = sample_document();
    doc.pages[0].text[0].id = 1;
    doc.pages[0].translation = Some(PageTranslation {
        status: PageTranslationStatus::InProgress,
        updated_at: 123,
    });
    doc.pages[0].text[0].translation = Some(TextTranslation {
        language: "en".to_owned(),
        added: false,
        source_block: None,
    });
    let project = Project {
        version: PROJECT_VERSION,
        doc,
        settings: Default::default(),
        ui: Default::default(),
        series: None,
        translation: Some(TranslationInfo {
            source_language: "es".to_owned(),
            target_language: "en".to_owned(),
            source_bundle: None,
            status: TranslationStatus::InProgress,
            updated_at: 999,
        }),
    };
    let bytes = project.to_bytes().unwrap();
    let back = Project::from_bytes(&bytes).unwrap();
    assert_eq!(back, project);
    assert_eq!(
        back.doc.pages[0].translation.as_ref().unwrap().status,
        PageTranslationStatus::InProgress
    );
    assert_eq!(
        back.doc.pages[0].text[0].translation.as_ref().unwrap(),
        &TextTranslation {
            language: "en".to_owned(),
            added: false,
            source_block: None,
        }
    );
}

#[test]
fn old_json_defaults_page_and_block_translation_to_none() {
    let raw = br#"{
        "version": 1,
        "doc": {
            "source": "",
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
    assert!(project.doc.pages[0].translation.is_none());
    assert!(project.doc.pages[0].text[0].translation.is_none());
}
