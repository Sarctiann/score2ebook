use std::path::Path;

use score2ebook_core::bundle::{read_bundle, write_bundle};
use score2ebook_core::model::{
    BlockKind, ChapterMark, Document, Finding, MathInfo, Meta, Page, PageKind,
    PageTranslationStatus, Rect, Region, RegionKind, RegionSource, ReviewStatus, TextBlock,
    TextTranslation,
};
use score2ebook_core::project::{
    DetectionMode, Project, Settings, TranslationInfo, TranslationStatus, UiSettings,
    PROJECT_VERSION,
};
use score2ebook_core::series::{sha256_hex, SeriesInfo, SeriesSource};
use score2ebook_ui::session::{Session, SessionRequest};
use serde_json::{json, Value};

const MARKER: &str = "<<traducción>>";

fn text(id: u32, rect: (f32, f32, f32, f32), content: &str, kind: BlockKind) -> TextBlock {
    TextBlock {
        id,
        rect: score2ebook_core::model::Rect::new(rect.0, rect.1, rect.2, rect.3),
        text: content.to_owned(),
        kind,
        translation: None,
    }
}

fn synthetic_page(translated: bool) -> Page {
    let mut added = text(
        3,
        (40.0, 500.0, 300.0, 520.0),
        &format!("{MARKER} Synthetic added caption"),
        BlockKind::Caption,
    );
    if translated {
        added.translation = Some(TextTranslation {
            language: "es".to_owned(),
            added: true,
            source_block: Some(4),
        });
    }
    Page {
        index: 0,
        size: (595.0, 842.0),
        kind: PageKind::Vector,
        columns: vec![score2ebook_core::model::Rect::new(
            40.0, 40.0, 555.0, 800.0,
        )],
        text: vec![
            text(1, (40.0, 60.0, 300.0, 80.0), "First paragraph", BlockKind::Prose),
            text(
                2,
                (40.0, 340.0, 300.0, 360.0),
                "Second paragraph",
                BlockKind::Prose,
            ),
            added,
        ],
        systems: Vec::new(),
        regions: vec![Region {
            id: 4,
            kind: RegionKind::Figure,
            rect: score2ebook_core::model::Rect::new(40.0, 200.0, 300.0, 300.0),
            system_ids: Vec::new(),
            caption: Some("Figure".to_owned()),
            source: RegionSource::Auto,
            angle_deg: None,
            math: None,
        }],
        absorbed_blocks: 1,
        absorbed: vec![text(
            7,
            (60.0, 220.0, 200.0, 240.0),
            "Inside image",
            BlockKind::Prose,
        )],
        skew_deg: 0.0,
        findings: Vec::<Finding>::new(),
        review: ReviewStatus::Pending,
        flow: None,
        translation: None,
        text_repair: None,
    }
}

fn project(pdf: &[u8], slice: bool, translated: bool) -> Project {
    let mut settings = Settings::default();
    settings.language = "es".to_owned();
    let mut translation = None;
    let mut series = None;
    if translated {
        settings.language = "en".to_owned();
        translation = Some(TranslationInfo {
            source_language: "es".to_owned(),
            target_language: "en".to_owned(),
            source_bundle: Some("book-slice-01.S2E".to_owned()),
            status: TranslationStatus::InProgress,
            updated_at: 50,
        });
    }
    if slice {
        series = Some(SeriesInfo {
            id: "s2e-0123456789abcdef".to_owned(),
            index: 1,
            total: Some(1),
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
            overlap_next: None,
            trailing_section: None,
            language: settings.language.clone(),
            created_at: 10,
            updated_at: 20,
        });
    }
    Project {
        version: PROJECT_VERSION,
        doc: Document {
            source: "book.pdf".to_owned(),
            meta: Meta {
                title: "Synthetic".to_owned(),
                author: None,
            },
            pages: vec![synthetic_page(translated)],
            chapters: Vec::new(),
        },
        settings,
        ui: UiSettings::default(),
        series,
        translation,
    }
}

fn pdf_bytes() -> Vec<u8> {
    let fixture = score2ebook_testkit::build_fixture(score2ebook_testkit::FixtureKind::ProseOnly);
    std::fs::read(fixture.path()).unwrap()
}

fn open_session(dir: &Path, name: &str, slice: bool, translated: bool) -> (Session, std::path::PathBuf) {
    let pdf = pdf_bytes();
    let project = project(&pdf, slice, translated);
    let path = dir.join(name);
    write_bundle(&path, &pdf, &project).unwrap();
    let session = Session::open(SessionRequest {
        source: path.clone(),
        pages: None,
        project: None,
        output: None,
        overrides: Default::default(),
    })
    .unwrap();
    (session, path)
}

fn status_and_body(session: &mut Session, method: &str, path: &str, body: &Value) -> (u16, Value) {
    let bytes = serde_json::to_vec(body).unwrap();
    let response = session.editor_mut().respond(method, path, &bytes);
    let status = response.status;
    let value = serde_json::from_slice(&response.body).unwrap_or(Value::Null);
    (status, value)
}

fn raw_status(session: &mut Session, method: &str, path: &str, body: &[u8]) -> (u16, String) {
    let response = session.editor_mut().respond(method, path, body);
    (
        response.status,
        String::from_utf8_lossy(&response.body).into_owned(),
    )
}

#[test]
fn translation_metadata_requires_a_slice_bundle() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, bundle) = open_session(dir.path(), "book.S2E", false, false);
    let body = json!({
        "source_language": "es",
        "target_language": "en",
        "source_bundle": "book-slice-01.S2E",
        "status": "in_progress"
    });
    let (status, text) = raw_status(
        &mut session,
        "PUT",
        "/api/translation",
        serde_json::to_vec(&body).unwrap().as_slice(),
    );
    assert_eq!(status, 400);
    assert_eq!(
        text,
        "translation requires a slice bundle with series metadata; run s2e split first"
    );
    let (_pdf, saved) = read_bundle(&bundle).unwrap();
    assert!(saved.translation.is_none());
    assert!(saved.series.is_none());
}

#[test]
fn translation_metadata_updates_meta_settings_and_series_and_persists() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, bundle) = open_session(dir.path(), "book-slice-01.S2E", true, false);
    let body = json!({
        "source_language": "es",
        "target_language": "en",
        "source_bundle": "book-slice-01.S2E",
        "status": "in_progress"
    });
    let (status, value) = status_and_body(&mut session, "PUT", "/api/translation", &body);
    assert_eq!(status, 200, "{value}");
    assert_eq!(value["translation"]["source_language"], "es");
    assert_eq!(value["translation"]["target_language"], "en");
    assert_eq!(value["translation"]["source_bundle"], "book-slice-01.S2E");
    assert_eq!(value["translation"]["status"], "in_progress");
    assert!(value["translation"]["updated_at"].as_u64().unwrap() > 0);
    assert_eq!(value["settings"]["language"], "en");
    assert_eq!(value["series"]["language"], "en");

    let meta = status_and_body(&mut session, "GET", "/api/meta", &json!({})).1;
    assert_eq!(meta["translation"]["target_language"], "en");
    assert_eq!(meta["settings"]["language"], "en");
    assert_eq!(meta["series"]["language"], "en");

    let events = session.editor_mut().take_events();
    assert!(events.iter().any(|event| event["type"] == "meta-changed"), "{events:?}");
    assert!(events.iter().any(|event| event["type"] == "settings-changed"), "{events:?}");

    assert_eq!(
        raw_status(&mut session, "POST", "/api/save", b"{}").0,
        200
    );
    let (_pdf, saved) = read_bundle(&bundle).unwrap();
    assert_eq!(saved.translation.as_ref().unwrap().target_language, "en");
    assert_eq!(saved.settings.language, "en");
    assert_eq!(saved.series.as_ref().unwrap().language, "en");

    let mut reopened = Session::open(SessionRequest {
        source: bundle,
        pages: None,
        project: None,
        output: None,
        overrides: Default::default(),
    })
    .unwrap();
    let meta = status_and_body(&mut reopened, "GET", "/api/meta", &json!({})).1;
    assert_eq!(meta["translation"]["target_language"], "en");
    assert_eq!(meta["series"]["language"], "en");
}

#[test]
fn translation_metadata_rejects_invalid_languages_targets_and_status() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, _bundle) = open_session(dir.path(), "book-slice-01.S2E", true, false);
    for body in [
        json!({"source_language": "spanish", "target_language": "en"}),
        json!({"source_language": "es", "target_language": "EN"}),
        json!({"source_language": "es", "target_language": "es"}),
        json!({"source_language": "es", "target_language": "en", "status": "done"}),
    ] {
        let (status, _text) = raw_status(
            &mut session,
            "PUT",
            "/api/translation",
            serde_json::to_vec(&body).unwrap().as_slice(),
        );
        assert_eq!(status, 400, "{body}");
    }
    let meta = status_and_body(&mut session, "GET", "/api/meta", &json!({})).1;
    assert!(meta["translation"].is_null());
    assert_eq!(meta["series"]["language"], "es");
}

#[test]
fn page_translation_marks_blocks_status_and_preserves_added_flags() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, bundle) = open_session(dir.path(), "book-slice-01.S2E", true, true);
    let page_before = status_and_body(&mut session, "GET", "/api/page/0", &json!({})).1;
    assert!(page_before["translation"].is_null());

    let body = json!({"status": "translated", "blocks": [1, 3]});
    let (status, page) = status_and_body(&mut session, "PUT", "/api/page/0/translation", &body);
    assert_eq!(status, 200, "{page}");
    assert_eq!(page["translation"]["status"], "translated");
    assert!(page["translation"]["updated_at"].as_u64().unwrap() > 0);
    let blocks = page["text"].as_array().unwrap();
    assert_eq!(blocks[0]["translation"]["language"], "en");
    assert_eq!(blocks[0]["translation"]["added"], false);
    assert_eq!(blocks[1]["translation"], Value::Null);
    assert_eq!(blocks[2]["translation"]["language"], "en");
    assert_eq!(blocks[2]["translation"]["added"], true);
    assert_eq!(blocks[2]["translation"]["source_block"], 4);

    let events = session.editor_mut().take_events();
    assert!(
        events
            .iter()
            .any(|event| event["type"] == "page-changed" && event["page"] == 0),
        "{events:?}"
    );

    // update_text keeps the translation flags intact.
    let mut texts: Vec<String> = blocks
        .iter()
        .map(|block| block["text"].as_str().unwrap().to_owned())
        .collect();
    texts[0] = "Translated first paragraph".to_owned();
    let (status, page) = status_and_body(
        &mut session,
        "PUT",
        "/api/page/0/text",
        &Value::Array(texts.into_iter().map(Value::String).collect()),
    );
    assert_eq!(status, 200);
    assert_eq!(page["text"][0]["text"], "Translated first paragraph");
    assert_eq!(page["text"][0]["translation"]["language"], "en");
    assert_eq!(page["text"][2]["translation"]["added"], true);

    assert_eq!(
        raw_status(&mut session, "POST", "/api/save", b"{}").0,
        200
    );
    let (_pdf, saved) = read_bundle(&bundle).unwrap();
    let saved_page = &saved.doc.pages[0];
    assert_eq!(
        saved_page.translation.as_ref().unwrap().status,
        PageTranslationStatus::Translated
    );
    assert_eq!(saved_page.text[0].translation.as_ref().unwrap().language, "en");
    assert!(saved_page.text[2].translation.as_ref().unwrap().added);
}

#[test]
fn page_translation_rejects_missing_metadata_unknown_absorbed_and_bad_status() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, _bundle) = open_session(dir.path(), "book-slice-01.S2E", true, false);
    let body = json!({"status": "translated", "blocks": [1]});
    let (status, text) = raw_status(
        &mut session,
        "PUT",
        "/api/page/0/translation",
        serde_json::to_vec(&body).unwrap().as_slice(),
    );
    assert_eq!(status, 400);
    assert!(text.contains("translation"), "{text}");

    let (mut session, _bundle) = open_session(dir.path(), "book-slice-02.S2E", true, true);
    let before = status_and_body(&mut session, "GET", "/api/page/0", &json!({})).1;
    for (body, expected) in [
        (json!({"status": "translated", "blocks": [99]}), "no text block 99 on this page"),
        (json!({"status": "translated", "blocks": [7]}), "no text block 7 on this page"),
    ] {
        let (status, text) = raw_status(
            &mut session,
            "PUT",
            "/api/page/0/translation",
            serde_json::to_vec(&body).unwrap().as_slice(),
        );
        assert_eq!(status, 400);
        assert_eq!(text, expected);
        let after = status_and_body(&mut session, "GET", "/api/page/0", &json!({})).1;
        assert_eq!(after, before);
    }
    let bad = json!({"status": "done"});
    let (status, _text) = raw_status(
        &mut session,
        "PUT",
        "/api/page/0/translation",
        serde_json::to_vec(&bad).unwrap().as_slice(),
    );
    assert_eq!(status, 400);
    let after = status_and_body(&mut session, "GET", "/api/page/0", &json!({})).1;
    assert_eq!(after, before);
}

#[test]
fn add_translation_edit_inserts_block_in_flow_and_persists() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, bundle) = open_session(dir.path(), "book-slice-01.S2E", true, true);
    let body = json!({
        "op": "add_translation",
        "rect": {"x0": 40, "y0": 400, "x1": 300, "y1": 440},
        "kind": "caption",
        "text": format!("{MARKER} Synthetic caption"),
        "language": "en",
        "after": {"kind": "region", "region": 4}
    });
    let (status, page) = status_and_body(&mut session, "POST", "/api/page/0/edit", &body);
    assert_eq!(status, 200, "{page}");
    let focus = &page["focus"];
    assert_eq!(focus["kind"], "text");
    let id = focus["id"].as_u64().unwrap() as u32;
    let block = page["text"]
        .as_array()
        .unwrap()
        .iter()
        .find(|block| block["id"] == id)
        .expect("new block present");
    assert_eq!(block["text"], format!("{MARKER} Synthetic caption"));
    assert_eq!(block["kind"], "caption");
    assert_eq!(block["translation"]["language"], "en");
    assert_eq!(block["translation"]["added"], true);
    assert_eq!(block["translation"]["source_block"], 4);
    let flow = page["flow"].as_array().unwrap();
    let region_pos = flow
        .iter()
        .position(|reference| reference == &json!({"kind": "region", "region": 4}))
        .unwrap();
    assert_eq!(flow[region_pos + 1], json!({"kind": "text", "block": id}));

    assert_eq!(
        raw_status(&mut session, "POST", "/api/save", b"{}").0,
        200
    );
    let (_pdf, saved) = read_bundle(&bundle).unwrap();
    assert!(saved.doc.pages[0]
        .text
        .iter()
        .any(|block| block.id == id && block.kind == BlockKind::Caption));
}

#[test]
fn add_translation_edit_rejects_bad_marker_geometry_and_language() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, _bundle) = open_session(dir.path(), "book-slice-01.S2E", true, true);
    let before = status_and_body(&mut session, "GET", "/api/page/0", &json!({})).1;
    let base = json!({
        "op": "add_translation",
        "rect": {"x0": 40, "y0": 400, "x1": 300, "y1": 440},
        "kind": "caption",
        "text": format!("{MARKER} Synthetic caption"),
        "language": "en"
    });
    let cases = [
        (
            {
                let mut body = base.clone();
                body["text"] = json!("No marker");
                body
            },
            "translation block must start with <<traducción>>",
        ),
        (
            {
                let mut body = base.clone();
                body["rect"] = json!({"x0": 50, "y0": 210, "x1": 100, "y1": 230});
                body
            },
            "translation block must be placed outside image regions",
        ),
        (
            {
                let mut body = base.clone();
                body["language"] = json!("fr");
                body
            },
            "does not match target language",
        ),
        (
            {
                let mut body = base.clone();
                body["after"] = json!({"kind": "region", "region": 99});
                body
            },
            "no region 99 on this page",
        ),
    ];
    for (body, expected) in cases {
        let (status, text) = raw_status(
            &mut session,
            "POST",
            "/api/page/0/edit",
            serde_json::to_vec(&body).unwrap().as_slice(),
        );
        assert_eq!(status, 400, "{body}");
        assert!(text.contains(expected), "{text} missing {expected}");
        let after = status_and_body(&mut session, "GET", "/api/page/0", &json!({})).1;
        assert_eq!(after, before, "{body}");
    }
}

#[test]
fn translation_mutations_are_journaled_with_exact_summaries() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, _bundle) = open_session(dir.path(), "book-slice-01.S2E", true, false);
    let translation = json!({
        "source_language": "es",
        "target_language": "en",
        "source_bundle": "book-slice-01.S2E",
        "status": "in_progress"
    });
    let response = session.editor_mut().respond_as(
        "PUT",
        "/api/translation",
        serde_json::to_vec(&translation).unwrap().as_slice(),
        Some("user"),
    );
    assert_eq!(response.status, 200);
    let page = json!({"status": "translated", "blocks": [1]});
    let response = session.editor_mut().respond_as(
        "PUT",
        "/api/page/0/translation",
        serde_json::to_vec(&page).unwrap().as_slice(),
        Some("user"),
    );
    assert_eq!(response.status, 200);

    let response = session
        .editor_mut()
        .respond_as("GET", "/api/changes?since=0", &[], Some("other"));
    let value: Value = serde_json::from_slice(&response.body).unwrap();
    let changes = value["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0]["kind"], "translation.set");
    assert_eq!(changes[0]["summary"], "translation metadata updated");
    assert_eq!(changes[1]["kind"], "page.translation");
    assert_eq!(changes[1]["page"], 0);
    assert_eq!(changes[1]["summary"], "page index 0: translation updated");
}

fn open_book_session(dir: &Path, name: &str) -> (Session, std::path::PathBuf) {
    let pdf = pdf_bytes();
    let mut project = project(&pdf, true, true);
    project.settings.detection_mode = DetectionMode::Book;
    let page = &mut project.doc.pages[0];
    page.text = vec![
        text(
            1,
            (40.0, 60.0, 400.0, 90.0),
            "1.7.4 Files",
            BlockKind::Heading,
        ),
        text(
            2,
            (40.0, 100.0, 400.0, 130.0),
            "First paragraph",
            BlockKind::Prose,
        ),
        text(
            3,
            (40.0, 310.0, 300.0, 330.0),
            "Figure 1",
            BlockKind::Caption,
        ),
        text(
            5,
            (40.0, 400.0, 400.0, 450.0),
            "let x = 1;\n  return x;",
            BlockKind::Code,
        ),
    ];
    page.regions = vec![
        Region {
            id: 4,
            kind: RegionKind::Figure,
            rect: Rect::new(40.0, 200.0, 300.0, 300.0),
            system_ids: Vec::new(),
            caption: Some("Figure 1".to_owned()),
            source: RegionSource::Auto,
            angle_deg: None,
            math: None,
        },
        Region {
            id: 6,
            kind: RegionKind::Formula,
            rect: Rect::new(120.0, 360.0, 420.0, 400.0),
            system_ids: Vec::new(),
            caption: None,
            source: RegionSource::Auto,
            angle_deg: None,
            math: Some(MathInfo {
                display: true,
                latex: None,
            }),
        },
    ];
    page.absorbed = vec![text(
        7,
        (130.0, 365.0, 400.0, 395.0),
        "a2 + b2 = c2",
        BlockKind::Prose,
    )];
    page.absorbed_blocks = 1;
    page.flow = None;
    project.doc.chapters = vec![ChapterMark {
        page: 0,
        title: "1.7.4 Files".to_owned(),
    }];
    let path = dir.join(name);
    write_bundle(&path, &pdf, &project).unwrap();
    let session = Session::open(SessionRequest {
        source: path.clone(),
        pages: None,
        project: None,
        output: None,
        overrides: Default::default(),
    })
    .unwrap();
    (session, path)
}

#[test]
fn book_text_edit_syncs_heading_mark_and_caption_and_persists() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, bundle) = open_book_session(dir.path(), "book-slice-01.S2E");
    let meta = status_and_body(&mut session, "GET", "/api/meta", &json!({})).1;
    assert_eq!(meta["settings"]["detection_mode"], "book");

    let texts = json!([
        "1.7.4 Archivos",
        "Primer párrafo",
        "Figura 1",
        "let x = 1;\n  return x;"
    ]);
    let (status, page) = status_and_body(&mut session, "PUT", "/api/page/0/text", &texts);
    assert_eq!(status, 200, "{page}");
    let regions = page["regions"].as_array().unwrap();
    let figure = regions.iter().find(|region| region["id"] == 4).unwrap();
    assert_eq!(figure["caption"], "Figura 1");
    let formula = regions.iter().find(|region| region["id"] == 6).unwrap();
    assert_eq!(formula["kind"], "formula");
    assert_eq!(formula["math"]["display"], true);
    assert!(formula["math"]["latex"].is_null());
    assert_eq!(page["text"][3]["kind"], "code");
    assert_eq!(page["text"][3]["text"], "let x = 1;\n  return x;");

    let preview = session
        .editor_mut()
        .respond("GET", "/api/page/0/preview", &[]);
    assert_eq!(preview.status, 200);
    let html = String::from_utf8_lossy(&preview.body).into_owned();
    assert!(html.contains(">1.7.4 Archivos</h2>"), "{html}");
    assert!(html.contains("class=\"caption\""), "{html}");
    assert!(html.contains("Figura 1</p>"), "{html}");
    assert!(
        html.contains("<pre") && html.contains("<code>let x = 1;\n  return x;</code>"),
        "{html}"
    );
    assert!(html.contains("alt=\"Formula\""), "{html}");
    assert!(!html.contains(MARKER), "{html}");

    assert_eq!(raw_status(&mut session, "POST", "/api/save", b"{}").0, 200);
    let (_pdf, saved) = read_bundle(&bundle).unwrap();
    assert_eq!(saved.doc.chapters[0].title, "1.7.4 Archivos");
    assert_eq!(
        saved.doc.pages[0].regions[0].caption.as_deref(),
        Some("Figura 1")
    );
    assert_eq!(saved.settings.detection_mode, DetectionMode::Book);

    let mut reopened = Session::open(SessionRequest {
        source: bundle,
        pages: None,
        project: None,
        output: None,
        overrides: Default::default(),
    })
    .unwrap();
    let meta = status_and_body(&mut reopened, "GET", "/api/meta", &json!({})).1;
    assert_eq!(meta["settings"]["detection_mode"], "book");
    let page = status_and_body(&mut reopened, "GET", "/api/page/0", &json!({})).1;
    assert_eq!(page["regions"][0]["caption"], "Figura 1");
    assert_eq!(page["text"][0]["text"], "1.7.4 Archivos");
}

#[test]
fn page_translation_rejects_code_blocks_without_partial_marks() {
    let dir = tempfile::tempdir().unwrap();
    let (mut session, _bundle) = open_book_session(dir.path(), "book-slice-02.S2E");
    let before = status_and_body(&mut session, "GET", "/api/page/0", &json!({})).1;

    for blocks in [json!([5]), json!([1, 5])] {
        let body = json!({"status": "translated", "blocks": blocks});
        let (status, text) = raw_status(
            &mut session,
            "PUT",
            "/api/page/0/translation",
            serde_json::to_vec(&body).unwrap().as_slice(),
        );
        assert_eq!(status, 400);
        assert_eq!(text, "block 5 is a code listing and is not translatable");
        let after = status_and_body(&mut session, "GET", "/api/page/0", &json!({})).1;
        assert_eq!(after, before);
    }

    let body = json!({"status": "translated", "blocks": [1, 2, 3]});
    let (status, page) = status_and_body(&mut session, "PUT", "/api/page/0/translation", &body);
    assert_eq!(status, 200, "{page}");
    assert_eq!(page["text"][0]["translation"]["language"], "en");
    assert_eq!(page["text"][1]["translation"]["language"], "en");
    assert_eq!(page["text"][2]["translation"]["language"], "en");
    assert_eq!(page["text"][3]["translation"], Value::Null);
}
