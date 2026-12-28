use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_testkit::build_fixture;
use score2ebook_ui::editor::Editor;

fn editor() -> (tempfile::TempDir, Editor) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(score2ebook_testkit::FixtureKind::WithChords);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let editor = Editor::new(
        pdf,
        doc,
        Default::default(),
        Some(dir.path().join("book.json")),
        Some(dir.path().join("book.epub")),
    );
    (dir, editor)
}

fn editor_without_paths() -> (tempfile::TempDir, Editor) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(score2ebook_testkit::FixtureKind::WithChords);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let mut doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    score2ebook_core::project::fill_metadata(&mut doc, &pdf_path);
    let editor = Editor::new(pdf, doc, Default::default(), None, None);
    (dir, editor)
}

fn editor_with_view_store() -> (tempfile::TempDir, std::path::PathBuf, Editor) {
    let (dir, editor) = editor();
    let source = dir.path().join("book.pdf");
    let recent = dir.path().join("recent.json");
    let key = score2ebook_core::recent::canonical_key(&source);
    let mut state = score2ebook_core::recent::RecentState::default();
    state.remember(&source);
    state.save_at(&recent).unwrap();
    let editor = editor.with_view_store(Some(score2ebook_core::recent::ViewStore::new(
        recent.clone(),
        Some(key),
    )));
    (dir, recent, editor)
}

#[test]
fn meta_reports_missing_paths_and_the_source() {
    let (_dir, mut editor) = editor_without_paths();
    let value: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/meta", &[]).body).unwrap();
    assert!(value["project"].is_null());
    assert!(value["output"].is_null());
    assert!(value["source"].as_str().unwrap().ends_with("book.pdf"));
}

#[test]
fn save_without_a_project_path_asks_for_one() {
    let (dir, mut editor) = editor_without_paths();
    assert_eq!(editor.respond("POST", "/api/save", &[]).status, 400);

    let path = dir.path().join("chosen.json");
    let body = serde_json::json!({ "project": path }).to_string();
    let response = editor.respond("POST", "/api/save", body.as_bytes());
    assert_eq!(response.status, 200);
    let value: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(value["path"], path.display().to_string());
    assert!(path.exists());
}

#[test]
fn saving_a_pdf_as_a_bundle_is_one_file() {
    let (dir, mut editor) = editor_without_paths();
    let bundle = dir.path().join("book.S2E");
    let body = serde_json::json!({ "bundle": bundle }).to_string();
    let response = editor.respond("POST", "/api/save", body.as_bytes());
    assert_eq!(response.status, 200);
    let value: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(value["path"], bundle.display().to_string());

    let (pdf, project) = score2ebook_core::bundle::read_bundle(&bundle).unwrap();
    assert_eq!(&pdf[..2], b"%P");
    assert_eq!(project.doc.pages.len(), 1);
    let meta: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/meta", &[]).body).unwrap();
    assert_eq!(meta["bundle"], bundle.display().to_string());

    let again = editor.respond("POST", "/api/save", &[]);
    assert_eq!(again.status, 200);
    let value: serde_json::Value = serde_json::from_slice(&again.body).unwrap();
    assert_eq!(value["path"], bundle.display().to_string());
}

#[test]
fn export_without_an_output_path_asks_for_one() {
    let (dir, mut editor) = editor_without_paths();
    assert_eq!(editor.respond("POST", "/api/export", &[]).status, 400);

    let output = dir.path().join("chosen.epub");
    let body = serde_json::json!({ "output": output }).to_string();
    let response = editor.respond("POST", "/api/export", body.as_bytes());
    assert_eq!(response.status, 200);
    let value: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(value["output"], output.display().to_string());
    assert!(output.exists());
}

#[test]
fn save_downloads_a_bundle_without_a_project_path() {
    let (_dir, mut editor) = editor_without_paths();
    let response = editor.respond("POST", "/api/save", br#"{"download":true}"#);
    assert_eq!(response.status, 200);
    let value: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(value["download"], "/download/project");
    assert!(value["name"].as_str().unwrap().ends_with(".S2E"));

    let download = editor.respond("GET", "/download/project", &[]);
    assert_eq!(download.status, 200);
    assert_eq!(&download.body[..2], b"PK");
    assert!(download.filename.as_deref().unwrap().ends_with(".S2E"));
}

// Removing an open file is only possible on Unix; on Windows the editor's
// PdfDoc still holds the file, so the byte-only fallback is covered there by
// `web-tests/bundle-check.mjs` running in the browser.
#[cfg(unix)]
#[test]
fn save_downloads_a_bundle_from_kept_source_bytes_when_the_file_is_gone() {
    let (dir, editor) = editor_without_paths();
    let bytes = std::fs::read(dir.path().join("book.pdf")).unwrap();
    let mut editor = editor.with_source_bytes(bytes);
    std::fs::remove_file(dir.path().join("book.pdf")).unwrap();

    let response = editor.respond("POST", "/api/save", br#"{"download":true}"#);
    assert_eq!(response.status, 200);
    let download = editor.respond("GET", "/download/project", &[]);
    assert_eq!(download.status, 200);
    let (pdf, project) = score2ebook_core::bundle::read_bundle_bytes(&download.body).unwrap();
    assert_eq!(&pdf[..2], b"%P");
    assert_eq!(project.doc.pages.len(), 1);
}

#[test]
fn export_downloads_the_book_without_an_output_path() {
    let (_dir, mut editor) = editor_without_paths();
    let response = editor.respond("POST", "/api/export", br#"{"download":true}"#);
    assert_eq!(response.status, 200);
    let value: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(value["download"], "/download/output");
    assert!(value["name"].as_str().unwrap().ends_with(".epub"));

    let download = editor.respond("GET", "/download/output", &[]);
    assert_eq!(download.status, 200);
    assert_eq!(&download.body[..2], b"PK");
    assert!(download.filename.as_deref().unwrap().ends_with(".epub"));
}

#[test]
fn the_editor_serves_the_display_endpoint() {
    let (_dir, mut editor) = editor();
    let response = editor.respond("GET", "/api/display?w=1352&h=878&dpr=2", &[]);
    assert_eq!(response.status, 200);
    let value: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    assert!(value.get("display").is_some());
}

#[test]
fn page_json_reports_regions_text_and_absorbed() {
    let (_dir, mut editor) = editor();
    let response = editor.respond("GET", "/api/page/0", &[]);
    assert_eq!(response.status, 200);
    let value: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    assert!(!value["regions"].as_array().unwrap().is_empty());
    assert!(!value["absorbed"].as_array().unwrap().is_empty());
}

#[test]
fn invalid_regions_are_rejected() {
    let (_dir, mut editor) = editor();
    let body = br#"[{"id":1,"rect":{"x0":-10.0,"y0":0.0,"x1":10.0,"y1":10.0},"system_ids":[],"caption":null,"source":"manual"}]"#;
    let response = editor.respond("PUT", "/api/page/0/regions", body);
    assert_eq!(response.status, 400);
}

#[test]
fn a_near_duplicate_region_is_rejected() {
    let (_dir, mut editor) = editor();
    let page: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    let existing = page["regions"][0].clone();
    let mut duplicate = existing.clone();
    duplicate["id"] = serde_json::json!(0);
    let body = serde_json::json!([existing, duplicate]).to_string();

    let response = editor.respond("PUT", "/api/page/0/regions", body.as_bytes());
    assert_eq!(response.status, 400);
    assert!(
        String::from_utf8_lossy(&response.body).contains("duplicates"),
        "{}",
        String::from_utf8_lossy(&response.body)
    );
}

#[test]
fn a_partial_overlap_is_allowed() {
    let (_dir, mut editor) = editor();
    let page: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    let existing = page["regions"][0].clone();
    let (x0, y0, x1, y1) = rect_parts(&existing);
    let page_height = page["size"][1].as_f64().unwrap();
    let w = x1 - x0;
    let h = y1 - y0;
    let (second_y0, second_y1) = if y1 + h * 0.4 <= page_height {
        (y1 - h * 0.1, y1 + h * 0.4)
    } else {
        (y0 - h * 0.4, y0 + h * 0.1)
    };
    let mut second = existing.clone();
    second["id"] = serde_json::json!(0);
    second["rect"] = serde_json::json!({
        "x0": x0,
        "y0": second_y0,
        "x1": x0 + w / 2.0,
        "y1": second_y1,
    });
    let body = serde_json::json!([existing, second]).to_string();

    let response = editor.respond("PUT", "/api/page/0/regions", body.as_bytes());
    assert_eq!(response.status, 200);
}

#[test]
fn regions_that_only_share_a_border_are_allowed() {
    let (_dir, mut editor) = editor();
    let page: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    let existing = page["regions"][0].clone();
    let (x0, y0, x1, y1) = rect_parts(&existing);
    let (second_y0, second_y1) = if y0 >= 4.0 {
        (y0 - 4.0, y0)
    } else {
        (y1, y1 + 4.0)
    };
    let mut second = existing.clone();
    second["id"] = serde_json::json!(0);
    second["rect"] = serde_json::json!({
        "x0": x0,
        "y0": second_y0,
        "x1": x1,
        "y1": second_y1,
    });
    let body = serde_json::json!([existing, second]).to_string();

    let response = editor.respond("PUT", "/api/page/0/regions", body.as_bytes());
    assert_eq!(response.status, 200);
}

fn rect_parts(region: &serde_json::Value) -> (f64, f64, f64, f64) {
    let rect = &region["rect"];
    (
        rect["x0"].as_f64().unwrap(),
        rect["y0"].as_f64().unwrap(),
        rect["x1"].as_f64().unwrap(),
        rect["y1"].as_f64().unwrap(),
    )
}

#[test]
fn a_valid_region_replacement_is_saved() {
    let (dir, mut editor) = editor();
    let body = br#"[{"id":9,"rect":{"x0":40.0,"y0":40.0,"x1":300.0,"y1":100.0},"system_ids":[],"caption":null,"source":"manual"}]"#;
    let response = editor.respond("PUT", "/api/page/0/regions", body);
    assert_eq!(response.status, 200);

    let loaded = score2ebook_core::project::Project::load(&dir.path().join("book.json")).unwrap();
    assert_eq!(
        loaded.doc.pages[0].regions[0].source,
        score2ebook_core::model::RegionSource::Manual
    );
}

#[test]
fn an_edit_cannot_turn_a_figure_into_a_score() {
    let (_dir, mut editor) = editor();
    let figure = br#"[{"id":99,"kind":"figure","rect":{"x0":40.0,"y0":40.0,"x1":300.0,"y1":100.0},"system_ids":[],"caption":null,"source":"manual"}]"#;
    assert_eq!(
        editor.respond("PUT", "/api/page/0/regions", figure).status,
        200
    );

    let without_kind = br#"[{"id":99,"rect":{"x0":40.0,"y0":40.0,"x1":300.0,"y1":100.0},"system_ids":[],"caption":null,"source":"manual"}]"#;
    assert_eq!(
        editor
            .respond("PUT", "/api/page/0/regions", without_kind)
            .status,
        200
    );

    let page: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    assert_eq!(page["regions"][0]["kind"], "figure");
}

#[test]
fn export_follows_the_destination_extension() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(score2ebook_testkit::FixtureKind::WithChords);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let out = dir.path().join("book.cbz");
    let mut editor = Editor::new(
        pdf,
        doc,
        Default::default(),
        Some(dir.path().join("book.json")),
        Some(out.clone()),
    );

    let response = editor.respond("POST", "/api/export", &[]);
    assert_eq!(response.status, 200);

    let file = std::fs::File::open(&out).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    assert!(zip.by_name("ComicInfo.xml").is_ok());
    assert!(zip.by_name("mimetype").is_err());
}

#[test]
fn a_page_preview_uses_the_epub_style_and_the_edited_crops() {
    let (_dir, mut editor) = editor();
    let response = editor.respond("GET", "/api/page/0/preview", &[]);
    assert_eq!(response.status, 200);
    let html = String::from_utf8_lossy(&response.body);
    assert!(html.contains("/epub/style.css"), "{html}");
    assert!(html.contains("/api/page/0/regions/1.png"), "{html}");
}

#[test]
fn a_crop_is_served_after_an_edit() {
    let (_dir, mut editor) = editor();
    let response = editor.respond("GET", "/api/page/0/regions/1.png", &[]);
    assert_eq!(response.status, 200);
    assert_eq!(&response.body[..8], b"\x89PNG\r\n\x1a\n");
}

#[test]
fn a_figure_absorbs_text_and_releases_it_when_removed() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(score2ebook_testkit::FixtureKind::WithChordsAndProse);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let mut editor = Editor::new(
        pdf,
        doc,
        Default::default(),
        Some(dir.path().join("book.json")),
        Some(dir.path().join("book.epub")),
    );
    let page: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    let rect = page["text"][0]["rect"].clone();
    let text = page["text"][0]["text"].clone();

    let figure = format!(
        r#"[{{"id":99,"kind":"figure","rect":{{"x0":{},"y0":{},"x1":{},"y1":{}}},"system_ids":[],"caption":null,"source":"manual"}}]"#,
        rect["x0"].as_f64().unwrap() - 10.0,
        rect["y0"].as_f64().unwrap() - 10.0,
        rect["x1"].as_f64().unwrap() + 10.0,
        rect["y1"].as_f64().unwrap() + 10.0
    );
    assert_eq!(
        editor
            .respond("PUT", "/api/page/0/regions", figure.as_bytes())
            .status,
        200
    );

    let page: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    assert!(
        page["text"]
            .as_array()
            .unwrap()
            .iter()
            .all(|block| block["text"] != text),
        "the covered block must leave the text flow"
    );
    assert!(!page["absorbed"].as_array().unwrap().is_empty());

    assert_eq!(
        editor.respond("PUT", "/api/page/0/regions", b"[]").status,
        200
    );
    let page: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    assert!(
        page["text"]
            .as_array()
            .unwrap()
            .iter()
            .any(|block| block["text"] == text),
        "removing the figure must return the text"
    );
}

#[test]
fn released_text_returns_to_its_reading_position() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(score2ebook_testkit::FixtureKind::ProseOnly);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let mut editor = Editor::new(
        pdf,
        doc,
        Default::default(),
        Some(dir.path().join("book.json")),
        Some(dir.path().join("book.epub")),
    );

    let page_texts = |editor: &mut Editor| -> Vec<String> {
        let page: serde_json::Value =
            serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
        page["text"]
            .as_array()
            .unwrap()
            .iter()
            .map(|block| block["text"].as_str().unwrap().to_owned())
            .collect()
    };

    let page: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    let before = page_texts(&mut editor);
    assert!(before.len() >= 3, "the fixture needs several prose blocks");
    let rect = page["text"][1]["rect"].clone();

    // A figure over the second block hides it, exactly like dragging a crop
    // upwards until it swallows the text above it.
    let figure = format!(
        r#"[{{"id":99,"kind":"figure","rect":{{"x0":{},"y0":{},"x1":{},"y1":{}}},"system_ids":[],"caption":null,"source":"manual"}}]"#,
        rect["x0"].as_f64().unwrap() - 10.0,
        rect["y0"].as_f64().unwrap() - 10.0,
        rect["x1"].as_f64().unwrap() + 10.0,
        rect["y1"].as_f64().unwrap() + 10.0
    );
    assert_eq!(
        editor
            .respond("PUT", "/api/page/0/regions", figure.as_bytes())
            .status,
        200
    );
    let mut without_covered = before.clone();
    without_covered.remove(1);
    assert_eq!(page_texts(&mut editor), without_covered);

    // Shrinking it back must return the block to where it was read, not after
    // the text that used to follow it.
    assert_eq!(
        editor.respond("PUT", "/api/page/0/regions", b"[]").status,
        200
    );
    assert_eq!(page_texts(&mut editor), before);
}

#[test]
fn the_preview_and_the_editor_share_one_server() {
    let (_dir, mut editor) = editor();
    for path in ["/", "/edit"] {
        let response = editor.respond("GET", path, &[]);
        assert_eq!(response.status, 200, "{path}");
        assert!(String::from_utf8_lossy(&response.body).contains("<title>s2e</title>"));
    }

    let meta: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/meta", &[]).body).unwrap();
    assert_eq!(meta["editor"], true);
}

#[test]
fn changing_the_colour_mode_refreshes_the_crops() {
    let (_dir, mut editor) = editor();
    let page: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    let id = page["regions"][0]["id"].as_u64().unwrap();
    let revision = page["revision"].as_u64().unwrap();

    let before = editor.respond("GET", &format!("/api/page/0/regions/{id}.png"), &[]);
    assert_eq!(before.body[25], 0, "grayscale by default");

    let settings =
        br#"{"target_width_px":1400,"dpi":300.0,"screen_px_height":1872,"color_mode":"srgb"}"#;
    assert_eq!(editor.respond("PUT", "/api/settings", settings).status, 200);

    let page: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    assert!(
        page["revision"].as_u64().unwrap() > revision,
        "settings must bump the page revision"
    );

    let after = editor.respond("GET", &format!("/api/page/0/regions/{id}.png"), &[]);
    assert_eq!(after.body[25], 2, "the crop must switch to RGB");
}

#[test]
fn text_style_settings_reach_the_exported_stylesheet() {
    let (dir, mut editor) = editor();
    let settings = br##"{"target_width_px":1400,"dpi":300.0,"screen_px_height":1872,"color_mode":"grayscale","text":{"line_height":1.5,"h2":{"size":1.8,"bold":true,"italic":false,"divider":true,"color":"#666666"},"h3":{"size":1.2,"bold":true,"italic":false,"divider":false,"color":"#444444"},"note":{"size":0.95,"bold":false,"italic":false,"divider":false,"color":"#555555"},"footnote":{"size":0.8,"bold":false,"italic":false,"divider":false,"color":"#666666"},"caption":{"size":0.85,"bold":false,"italic":true,"divider":false,"color":"#555555"},"divider":{"width":60,"weight":2,"color":"#123456"}}}"##;
    assert_eq!(editor.respond("PUT", "/api/settings", settings).status, 200);

    let response = editor.respond("POST", "/api/export", &[]);
    assert_eq!(response.status, 200);

    let file = std::fs::File::open(dir.path().join("book.epub")).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    let mut css = String::new();
    let mut entry = zip.by_name("OEBPS/style.css").unwrap();
    std::io::Read::read_to_string(&mut entry, &mut css).unwrap();
    assert!(css.contains("line-height: 1.5"), "{css}");
    assert!(css.contains("font-size: 1.8em"), "{css}");
    assert!(css.contains("#666666"), "{css}");
    assert!(css.contains("font-style: normal"), "{css}");
    assert!(css.contains("h2::after"), "{css}");
    assert!(
        css.contains("margin: .4em auto 0"),
        "the rule must centre: {css}"
    );
    assert!(css.contains("width: 60%"), "{css}");
    assert!(css.contains("height: 2px"), "{css}");
    assert!(css.contains("#123456"), "{css}");
}

#[test]
fn invalid_text_style_is_rejected() {
    let (_dir, mut editor) = editor();
    let settings = br##"{"target_width_px":1400,"dpi":300.0,"screen_px_height":1872,"color_mode":"grayscale","text":{"line_height":3.0,"h2":{"size":1.45,"bold":true,"italic":false,"divider":false,"color":"#222222"},"h3":{"size":1.12,"bold":true,"italic":false,"divider":false,"color":"#444444"},"note":{"size":0.9,"bold":false,"italic":true,"divider":false,"color":"#555555"},"footnote":{"size":0.85,"bold":false,"italic":false,"divider":false,"color":"#666666"},"caption":{"size":0.9,"bold":false,"italic":true,"divider":false,"color":"#555555"},"divider":{"width":100,"weight":1,"color":"#bbbbbb"}}}"##;
    assert_eq!(editor.respond("PUT", "/api/settings", settings).status, 400);
}

#[test]
fn text_can_be_edited_from_the_editor() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(score2ebook_testkit::FixtureKind::WithChordsAndProse);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let mut editor = Editor::new(
        pdf,
        doc,
        Default::default(),
        Some(dir.path().join("book.json")),
        Some(dir.path().join("book.epub")),
    );

    let page: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    let revision = page["revision"].as_u64().unwrap();
    let mut texts: Vec<String> = page["text"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| block["text"].as_str().unwrap().to_owned())
        .collect();
    texts[0] = "texto corregido".to_owned();

    let body = serde_json::to_string(&texts).unwrap();
    assert_eq!(
        editor
            .respond("PUT", "/api/page/0/text", body.as_bytes())
            .status,
        200
    );

    let page: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    assert_eq!(page["text"][0]["text"], "texto corregido");
    assert!(page["revision"].as_u64().unwrap() > revision);

    let preview = editor.respond("GET", "/api/page/0/preview", &[]);
    assert!(
        String::from_utf8_lossy(&preview.body).contains("data-block=\"0\""),
        "the preview must tag blocks for linking"
    );

    assert_eq!(editor.respond("PUT", "/api/page/0/text", b"[]").status, 400);
}

#[test]
fn save_settings_persists_preferences_outside_the_project() {
    let (dir, editor) = editor();
    let prefs = dir.path().join("prefs").join("settings.json");
    let mut editor = editor.with_settings_path(prefs.clone());

    let meta: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/meta", &[]).body).unwrap();
    assert_eq!(meta["settings_path"], prefs.display().to_string());
    assert_eq!(meta["saved_settings"], meta["settings"]);

    let mut settings = meta["settings"].clone();
    settings["target_width_px"] = serde_json::json!(1234);
    let body = serde_json::to_vec(&settings).unwrap();
    assert_eq!(editor.respond("PUT", "/api/settings", &body).status, 200);

    let response = editor.respond("POST", "/api/settings/save", &[]);
    assert_eq!(response.status, 200);
    let saved: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(saved["path"], prefs.display().to_string());
    assert_eq!(saved["saved_settings"]["target_width_px"], 1234);

    let stored: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&prefs).unwrap()).unwrap();
    assert_eq!(stored["target_width_px"], 1234);

    let meta: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/meta", &[]).body).unwrap();
    assert_eq!(meta["saved_settings"]["target_width_px"], 1234);

    // A fresh editor reads the stored preferences, so the form starts clean.
    let mut fresh = editor.with_settings_path(prefs.clone());
    let meta: serde_json::Value =
        serde_json::from_slice(&fresh.respond("GET", "/api/meta", &[]).body).unwrap();
    assert_eq!(meta["saved_settings"], meta["settings"]);
}

#[test]
#[ignore = "figure detection is paused until the hybrid redesign"]
fn an_automatic_figure_can_be_deleted_and_restores_its_text() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(score2ebook_testkit::FixtureKind::FullPagePhoto);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let mut editor = Editor::new(
        pdf,
        doc,
        Default::default(),
        Some(dir.path().join("book.json")),
        Some(dir.path().join("book.epub")),
    );

    let page: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    assert_eq!(page["regions"].as_array().unwrap().len(), 1);
    let absorbed_before = page["absorbed"].as_array().unwrap().len();

    assert_eq!(
        editor.respond("PUT", "/api/page/0/regions", b"[]").status,
        200
    );
    let page: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    assert!(page["regions"].as_array().unwrap().is_empty());
    assert_eq!(page["absorbed"].as_array().unwrap().len(), 0);
    assert_eq!(absorbed_before, 0, "a photo with a caption absorbs no text");
    assert!(
        page["text"]
            .as_array()
            .unwrap()
            .iter()
            .any(|block| block["text"].as_str().unwrap().contains("Una foto")),
        "the caption comes back as text"
    );
}

#[test]
fn the_project_can_be_saved_on_demand() {
    let (dir, mut editor) = editor();
    assert!(!dir.path().join("book.json").exists());

    let response = editor.respond("POST", "/api/save", &[]);
    assert_eq!(response.status, 200);
    let saved: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(
        saved["path"],
        dir.path().join("book.json").display().to_string()
    );
    assert!(dir.path().join("book.json").exists());
}

#[test]
fn view_changes_are_stored_globally_and_never_in_the_project() {
    use score2ebook_core::project::{Project, UiSettings};

    let (dir, recent, mut editor) = editor_with_view_store();
    let body = br#"{"preset":"7","orientation":"landscape","fit":true,"font_family":"sans-serif","font_size":20,"reading_theme":"dark","mode":"preview","current_page":0}"#;
    assert_eq!(editor.respond("PUT", "/api/ui", body).status, 200);

    let meta: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/meta", &[]).body).unwrap();
    assert_eq!(meta["ui"]["preset"], "7");
    assert_eq!(meta["ui"]["mode"], "preview");
    assert_eq!(meta["ui"]["current_page"], 0);

    let state = score2ebook_core::recent::load_at(&recent);
    assert_eq!(state.ui.preset.as_deref(), Some("7"));
    assert_eq!(state.ui.mode.as_deref(), Some("preview"));
    assert_eq!(state.last_page(&dir.path().join("book.pdf")), Some(0));

    assert!(!dir.path().join("book.json").exists());
    assert_eq!(editor.respond("POST", "/api/save", &[]).status, 200);
    let project = Project::load(&dir.path().join("book.json")).unwrap();
    assert_eq!(project.ui, UiSettings::default());
}

#[test]
fn an_invalid_view_mode_is_rejected() {
    let (_dir, _recent, mut editor) = editor_with_view_store();
    assert_eq!(
        editor
            .respond("PUT", "/api/ui", br#"{"mode":"slideshow"}"#)
            .status,
        400
    );
}

#[test]
fn invalid_ui_options_are_rejected() {
    let (_dir, mut editor) = editor();
    for body in [
        br#"{"orientation":"diagonal"}"#.as_slice(),
        br#"{"reading_theme":"sepia"}"#.as_slice(),
        br#"{"font_size":80}"#.as_slice(),
        br#"{"preset":"gigantic"}"#.as_slice(),
        br#"{"mode":"slideshow"}"#.as_slice(),
    ] {
        assert_eq!(editor.respond("PUT", "/api/ui", body).status, 400);
    }
}

#[test]
fn saving_a_bundle_writes_the_pdf_and_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(score2ebook_testkit::FixtureKind::WithChords);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let bundle = dir.path().join("book.S2E");
    let mut editor = Editor::new(
        pdf,
        doc,
        Default::default(),
        Some(dir.path().join("book.json")),
        Some(dir.path().join("book.epub")),
    )
    .with_bundle(bundle.clone(), pdf_path.clone());

    let response = editor.respond("POST", "/api/save", &[]);
    assert_eq!(response.status, 200);
    let saved: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(saved["path"], bundle.display().to_string());

    let (stored_pdf, project) = score2ebook_core::bundle::read_bundle(&bundle).unwrap();
    assert_eq!(stored_pdf, std::fs::read(&pdf_path).unwrap());
    assert_eq!(project.doc.pages.len(), 1);
}

#[test]
fn saving_a_bundle_to_a_chosen_path() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(score2ebook_testkit::FixtureKind::WithChords);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let bundle = dir.path().join("book.S2E");
    let mut editor = Editor::new(
        pdf,
        doc,
        Default::default(),
        Some(dir.path().join("book.json")),
        Some(dir.path().join("book.epub")),
    )
    .with_bundle(bundle, pdf_path);

    let chosen = dir.path().join("chosen.S2E");
    let body = serde_json::json!({ "bundle": chosen }).to_string();
    let response = editor.respond("POST", "/api/save", body.as_bytes());
    assert_eq!(response.status, 200);
    let saved: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(saved["path"], chosen.display().to_string());
    assert!(chosen.exists());
    assert!(score2ebook_core::bundle::read_bundle(&chosen).is_ok());
}

fn photo_editor() -> (tempfile::TempDir, Editor) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(score2ebook_testkit::FixtureKind::FullPagePhoto);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let editor = Editor::new(
        pdf,
        doc,
        Default::default(),
        Some(dir.path().join("book.json")),
        Some(dir.path().join("book.epub")),
    );
    (dir, editor)
}

#[test]
fn the_review_list_has_one_entry_per_page_with_all_its_findings() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(score2ebook_testkit::FixtureKind::FullPagePhoto);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let mut doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    doc.pages[0]
        .findings
        .push(score2ebook_core::model::Finding {
            kind: score2ebook_core::model::FindingKind::ZeroRegions,
            detail: "1 system but no regions".to_owned(),
        });
    let mut editor = Editor::new(
        pdf,
        doc,
        Default::default(),
        Some(dir.path().join("book.json")),
        Some(dir.path().join("book.epub")),
    );

    let review: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/review", &[]).body).unwrap();
    let list = review.as_array().unwrap();
    assert_eq!(list.len(), 1, "{review}");
    assert_eq!(list[0]["page"], 0);
    assert_eq!(list[0]["status"], "pending");
    let findings = list[0]["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 2, "{review}");
    assert!(findings
        .iter()
        .any(|finding| finding["kind"] == "possible_figure"));
    assert!(findings
        .iter()
        .any(|finding| finding["kind"] == "zero_regions"));
}

#[test]
fn review_status_transitions_are_saved() {
    let (dir, mut editor) = photo_editor();
    for (body, expected) in [
        (br#"{"status":"pending"}"#.as_slice(), "pending"),
        (br#"{"status":"visited"}"#.as_slice(), "visited"),
        (br#"{"status":"resolved"}"#.as_slice(), "resolved"),
    ] {
        let response = editor.respond("PUT", "/api/page/0/review", body);
        assert_eq!(
            response.status,
            200,
            "{}",
            String::from_utf8_lossy(&response.body)
        );
        let value: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
        assert_eq!(value["status"], expected);
    }

    let loaded = score2ebook_core::project::Project::load(&dir.path().join("book.json")).unwrap();
    assert_eq!(
        loaded.doc.pages[0].review,
        score2ebook_core::model::ReviewStatus::Resolved
    );
}

#[test]
fn review_on_a_page_without_findings_is_rejected() {
    let (_dir, mut editor) = editor();
    assert_eq!(
        editor
            .respond("PUT", "/api/page/0/review", br#"{"status":"resolved"}"#)
            .status,
        404
    );
}

#[test]
fn meta_counts_unresolved_pages() {
    let (_dir, mut editor) = photo_editor();
    let meta: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/meta", &[]).body).unwrap();
    assert_eq!(meta["unresolved"], 1);
    assert_eq!(meta["pages"][0]["review"], "pending");

    editor.respond("PUT", "/api/page/0/review", br#"{"status":"resolved"}"#);
    let meta: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/meta", &[]).body).unwrap();
    assert_eq!(meta["unresolved"], 0);
}

#[test]
fn export_counts_unresolved_pages_without_blocking() {
    let (_dir, mut editor) = photo_editor();
    let response = editor.respond("POST", "/api/export", &[]);
    assert_eq!(response.status, 200);
    let value: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(value["unresolved"], 1);
}

#[test]
fn a_bundle_keeps_the_review_status_after_save() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(score2ebook_testkit::FixtureKind::FullPagePhoto);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let bundle = dir.path().join("book.S2E");
    let mut editor = Editor::new(
        pdf,
        doc,
        Default::default(),
        Some(dir.path().join("book.json")),
        Some(dir.path().join("book.epub")),
    )
    .with_bundle(bundle.clone(), pdf_path.clone());

    assert_eq!(
        editor
            .respond("PUT", "/api/page/0/review", br#"{"status":"resolved"}"#)
            .status,
        200
    );
    assert_eq!(editor.respond("POST", "/api/save", &[]).status, 200);

    let (_, project) = score2ebook_core::bundle::read_bundle(&bundle).unwrap();
    assert_eq!(
        project.doc.pages[0].review,
        score2ebook_core::model::ReviewStatus::Resolved
    );
}

fn flow_editor() -> (tempfile::TempDir, Editor) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(score2ebook_testkit::FixtureKind::WithCaption);
    let pdf_path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let editor = Editor::new(
        pdf,
        doc,
        Default::default(),
        Some(dir.path().join("book.json")),
        Some(dir.path().join("book.epub")),
    );
    (dir, editor)
}

fn page_flow(editor: &mut Editor) -> Vec<(String, u32)> {
    let page: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    page["flow"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            let kind = item["kind"].as_str().unwrap().to_owned();
            let id = item["block"].as_u64().or(item["region"].as_u64()).unwrap() as u32;
            (kind, id)
        })
        .collect()
}

fn preview_refs(editor: &mut Editor) -> Vec<(String, u32)> {
    let html = String::from_utf8_lossy(&editor.respond("GET", "/api/page/0/preview", &[]).body)
        .to_string();
    let mut refs = Vec::new();
    let mut rest = html.as_str();
    loop {
        let text = rest.find("data-flow-block=\"");
        let region = rest.find("data-region=\"");
        let (kind, at, prefix) = match (text, region) {
            (Some(t), Some(r)) if t < r => ("text", t, "data-flow-block=\""),
            (Some(_), Some(r)) => ("region", r, "data-region=\""),
            (Some(t), None) => ("text", t, "data-flow-block=\""),
            (None, Some(r)) => ("region", r, "data-region=\""),
            (None, None) => break,
        };
        let tail = &rest[at + prefix.len()..];
        let id: u32 = tail.split('"').next().unwrap().parse().unwrap();
        refs.push((kind.to_owned(), id));
        rest = tail;
    }
    refs
}

fn flow_body(flow: &[(String, u32)]) -> Vec<u8> {
    serde_json::json!({
        "flow": flow
            .iter()
            .map(|(kind, id)| {
                if kind == "text" {
                    serde_json::json!({"kind": "text", "block": id})
                } else {
                    serde_json::json!({"kind": "region", "region": id})
                }
            })
            .collect::<Vec<_>>()
    })
    .to_string()
    .into_bytes()
}

#[test]
fn the_page_json_exposes_the_resolved_flow() {
    let (_dir, mut editor) = flow_editor();
    assert!(!page_flow(&mut editor).is_empty());
}

#[test]
fn a_flow_put_reorders_the_page_and_the_preview() {
    let (_dir, mut editor) = flow_editor();
    let mut flow = page_flow(&mut editor);
    flow.reverse();
    let response = editor.respond("PUT", "/api/page/0/flow", &flow_body(&flow));
    assert_eq!(
        response.status,
        200,
        "{}",
        String::from_utf8_lossy(&response.body)
    );
    assert_eq!(page_flow(&mut editor), flow);
    assert_eq!(preview_refs(&mut editor), flow);
}

#[test]
fn a_flow_with_duplicate_or_unknown_refs_is_rejected() {
    let (_dir, mut editor) = flow_editor();
    let flow = page_flow(&mut editor);
    let text_id = flow
        .iter()
        .find(|(kind, _)| kind == "text")
        .map(|(_, id)| *id)
        .unwrap();
    let duplicate = serde_json::json!({
        "flow": [
            {"kind": "text", "block": text_id},
            {"kind": "text", "block": text_id}
        ]
    });
    assert_eq!(
        editor
            .respond("PUT", "/api/page/0/flow", duplicate.to_string().as_bytes())
            .status,
        400
    );
    let unknown = br#"{"flow":[{"kind":"region","region":999}]}"#;
    assert_eq!(
        editor.respond("PUT", "/api/page/0/flow", unknown).status,
        400
    );
}

#[test]
fn a_region_edit_after_a_drag_keeps_the_order() {
    let (_dir, mut editor) = flow_editor();
    let mut flow = page_flow(&mut editor);
    flow.reverse();
    assert_eq!(
        editor
            .respond("PUT", "/api/page/0/flow", &flow_body(&flow))
            .status,
        200
    );

    let page: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/page/0", &[]).body).unwrap();
    let regions = page["regions"].to_string();
    assert_eq!(
        editor
            .respond("PUT", "/api/page/0/regions", regions.as_bytes())
            .status,
        200
    );
    assert_eq!(page_flow(&mut editor), flow);
}

#[test]
fn meta_reports_the_build_version() {
    let (_dir, mut editor) = editor_without_paths();
    let value: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/meta", &[]).body).unwrap();
    let version = value["version"].as_str().expect("meta has a version");
    assert!(version.starts_with('v'), "{version}");
}

#[test]
fn pending_pages_and_writes_are_refused_while_detecting() {
    use score2ebook_core::pdf::PdfDoc;
    use score2ebook_core::pipeline::{detect_pages, Options};
    use score2ebook_ui::progress::Detection;

    let (dir, editor) = editor();
    let detection = Detection::new(1);
    let mut editor = editor.with_detection(detection.clone());

    let meta: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/meta", &[]).body).unwrap();
    assert_eq!(meta["progress"]["state"], "detecting");
    assert_eq!(meta["progress"]["done"], 0);
    assert_eq!(meta["pages"][0]["ready"], false);
    assert_eq!(editor.respond("GET", "/api/page/0", &[]).status, 409);
    assert_eq!(editor.respond("PUT", "/api/page/0/text", b"[]").status, 409);

    let pdf = PdfDoc::open(&dir.path().join("book.pdf")).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    detection.finish(doc, score2ebook_core::project::DetectionMode::Auto);

    let meta: serde_json::Value =
        serde_json::from_slice(&editor.respond("GET", "/api/meta", &[]).body).unwrap();
    assert_eq!(meta["progress"]["state"], "ready");
    assert_eq!(meta["pages"][0]["ready"], true);
    assert_eq!(editor.respond("GET", "/api/page/0", &[]).status, 200);
}

fn editor_for(kind: score2ebook_testkit::FixtureKind) -> (tempfile::TempDir, Editor) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(kind);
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

fn page_value(editor: &mut Editor, index: u32) -> serde_json::Value {
    let response = editor.respond("GET", &format!("/api/page/{index}"), &[]);
    assert_eq!(response.status, 200);
    serde_json::from_slice(&response.body).unwrap()
}

fn post_edit(editor: &mut Editor, edit: serde_json::Value) -> (u16, serde_json::Value) {
    let body = edit.to_string();
    let response = editor.respond("POST", "/api/page/0/edit", body.as_bytes());
    let status = response.status;
    let value = serde_json::from_slice(&response.body).unwrap_or(serde_json::Value::Null);
    (status, value)
}

#[test]
fn the_edit_endpoint_splits_a_text_block_and_saves_both_halves() {
    let (dir, mut editor) = editor_for(score2ebook_testkit::FixtureKind::WithChordsAndProse);
    let page = page_value(&mut editor, 0);
    let block = page["text"][0].clone();
    let id = block["id"].as_u64().unwrap();
    let at = (block["rect"]["y0"].as_f64().unwrap() + block["rect"]["y1"].as_f64().unwrap()) / 2.0;
    let text = block["text"].as_str().unwrap().to_owned();

    let (status, value) = post_edit(
        &mut editor,
        serde_json::json!({
            "op": "split", "kind": "text", "id": id, "axis": "horizontal", "at": at
        }),
    );

    assert_eq!(status, 200);
    assert_eq!(
        value["focus"],
        serde_json::json!({ "kind": "text", "id": id })
    );
    assert_eq!(
        value["text"].as_array().unwrap().len(),
        page["text"].as_array().unwrap().len() + 1
    );

    let saved = score2ebook_core::project::Project::load(&dir.path().join("book.json")).unwrap();
    let blocks = &saved.doc.pages[0].text;
    let first = blocks.iter().find(|item| u64::from(item.id) == id).unwrap();
    let second = blocks
        .iter()
        .find(|item| item.id != first.id && format!("{} {}", first.text, item.text) == text);
    assert!(
        second.is_some(),
        "both halves should be saved and keep every word: {:?}",
        blocks.iter().map(|item| &item.text).collect::<Vec<_>>()
    );

    // The bundle is the file the user reopens: it carries the edit too.
    let bundle = dir.path().join("book.S2E");
    let body = serde_json::json!({ "bundle": bundle }).to_string();
    assert_eq!(
        editor.respond("POST", "/api/save", body.as_bytes()).status,
        200
    );
    let (_, reopened) = score2ebook_core::bundle::read_bundle(&bundle).unwrap();
    assert_eq!(reopened.doc.pages[0].text.len(), blocks.len());
    assert!(reopened.doc.pages[0]
        .text
        .iter()
        .any(|item| format!("{} {}", first.text, item.text) == text));
}

#[test]
fn the_edit_endpoint_merges_two_regions_and_serves_the_union_crop() {
    let (_dir, mut editor) = editor();
    let page = page_value(&mut editor, 0);
    let id = page["regions"][0]["id"].as_u64().unwrap();
    let rect = page["regions"][0]["rect"].clone();
    let at = (rect["y0"].as_f64().unwrap() + rect["y1"].as_f64().unwrap()) / 2.0;

    let (status, split) = post_edit(
        &mut editor,
        serde_json::json!({
            "op": "split", "kind": "region", "id": id, "axis": "horizontal", "at": at
        }),
    );
    assert_eq!(status, 200);
    let ids: Vec<u64> = split["regions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|region| region["id"].as_u64().unwrap())
        .collect();
    assert_eq!(ids.len(), 2);

    let (status, merged) = post_edit(
        &mut editor,
        serde_json::json!({ "op": "merge", "kind": "region", "ids": ids }),
    );

    assert_eq!(status, 200);
    let regions = merged["regions"].as_array().unwrap();
    assert_eq!(regions.len(), 1);
    assert_eq!(regions[0]["id"].as_u64().unwrap(), id);
    assert_eq!(regions[0]["rect"], rect);
    assert_eq!(
        merged["focus"],
        serde_json::json!({ "kind": "region", "id": id })
    );
    let crop = editor.respond("GET", &format!("/api/page/0/regions/{id}.png"), &[]);
    assert_eq!(crop.status, 200);
    assert_eq!(&crop.body[..8], b"\x89PNG\r\n\x1a\n");
}

#[test]
fn turning_a_region_into_text_drops_its_crop_and_saves_the_release() {
    let (dir, mut editor) = editor();
    let page = page_value(&mut editor, 0);
    let id = page["regions"][0]["id"].as_u64().unwrap();

    let (status, value) = post_edit(
        &mut editor,
        serde_json::json!({ "op": "region", "id": id, "kind": null }),
    );

    assert_eq!(status, 200);
    assert!(value["regions"].as_array().unwrap().is_empty());
    assert!(value["absorbed"].as_array().unwrap().is_empty());
    assert_eq!(
        editor
            .respond("GET", &format!("/api/page/0/regions/{id}.png"), &[])
            .status,
        404
    );
    let saved = score2ebook_core::project::Project::load(&dir.path().join("book.json")).unwrap();
    assert!(saved.doc.pages[0].regions.is_empty());
}

#[test]
fn the_edit_endpoint_turns_a_text_block_into_a_figure() {
    let (_dir, mut editor) = editor_for(score2ebook_testkit::FixtureKind::WithChordsAndProse);
    let page = page_value(&mut editor, 0);
    let block = page["text"][0].clone();
    let id = block["id"].as_u64().unwrap();

    let (status, value) = post_edit(
        &mut editor,
        serde_json::json!({ "op": "figure", "block": id }),
    );

    assert_eq!(status, 200);
    let region = value["regions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|region| region["kind"] == "figure")
        .expect("the block should become a figure");
    assert_eq!(region["rect"], block["rect"]);
    assert_eq!(value["focus"]["kind"], "region");
    assert_eq!(value["focus"]["id"], region["id"]);
    assert!(
        value["text"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["id"] != block["id"]),
        "the block leaves the text flow"
    );
}

#[test]
fn an_edit_on_an_unknown_item_is_rejected() {
    let (_dir, mut editor) = editor();
    for edit in [
        serde_json::json!({ "op": "merge", "kind": "text", "ids": [1, 999] }),
        serde_json::json!({ "op": "split", "kind": "region", "id": 999, "axis": "vertical", "at": 100.0 }),
        serde_json::json!({ "op": "region", "id": 999, "kind": "figure" }),
        serde_json::json!({ "op": "figure", "block": 999 }),
    ] {
        let (status, _) = post_edit(&mut editor, edit.clone());
        assert_eq!(status, 400, "{edit}");
    }
    let (status, _) = post_edit(&mut editor, serde_json::json!({ "op": "nonsense" }));
    assert_eq!(status, 400);
}

#[test]
fn the_edit_endpoint_changes_a_block_kind_and_undo_restores_it() {
    let (dir, mut editor) = editor_for(score2ebook_testkit::FixtureKind::WithChordsAndProse);
    let page = page_value(&mut editor, 0);
    let block = page["text"][0].clone();
    let id = block["id"].as_u64().unwrap();

    let (status, value) = post_edit(
        &mut editor,
        serde_json::json!({ "op": "set_kind", "block": id, "kind": "caption" }),
    );

    assert_eq!(status, 200);
    assert_eq!(
        value["focus"],
        serde_json::json!({ "kind": "text", "id": id })
    );
    assert_eq!(value["text"][0]["kind"], "caption");
    let saved = score2ebook_core::project::Project::load(&dir.path().join("book.json")).unwrap();
    assert_eq!(
        saved.doc.pages[0].text[0].kind,
        score2ebook_core::model::BlockKind::Caption
    );

    let response = editor.respond("POST", "/api/page/0/undo", &[]);
    assert_eq!(response.status, 200);
    let undone: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(undone["text"][0]["kind"], block["kind"]);

    let (status, _) = post_edit(
        &mut editor,
        serde_json::json!({ "op": "set_kind", "block": 999, "kind": "caption" }),
    );
    assert_eq!(status, 400);
}
