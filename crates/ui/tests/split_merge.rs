use std::path::{Path, PathBuf};

use score2ebook_core::bundle::{read_bundle, write_bundle};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_core::project::fill_metadata;
use score2ebook_core::series::{series_id_for, sha256_hex};
use score2ebook_testkit::{build_fixture, build_pages, FixtureKind};
use score2ebook_ui::editor::Editor;
use score2ebook_ui::progress::Detection;
use serde_json::{json, Value};

fn editor_with_pages(dir: &Path, count: usize) -> (Editor, PathBuf, Vec<u8>) {
    std::fs::create_dir_all(dir).unwrap();
    let fixture = build_pages(count);
    let pdf_path = dir.join("book.pdf");
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf_bytes = std::fs::read(&pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let mut doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    fill_metadata(&mut doc, &pdf_path);
    let editor = Editor::new(
        pdf,
        doc,
        Default::default(),
        Some(dir.join("book.json")),
        None,
    );
    (editor, pdf_path, pdf_bytes)
}

fn editor_with_fixture(dir: &Path, kind: FixtureKind, name: &str) -> (Editor, Vec<u8>) {
    std::fs::create_dir_all(dir).unwrap();
    let fixture = build_fixture(kind);
    let pdf_path = dir.join(name);
    std::fs::copy(fixture.path(), &pdf_path).unwrap();
    let pdf_bytes = std::fs::read(&pdf_path).unwrap();
    let pdf = PdfDoc::open(&pdf_path).unwrap();
    let mut doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    fill_metadata(&mut doc, &pdf_path);
    let editor = Editor::new(
        pdf,
        doc,
        Default::default(),
        Some(dir.join(format!("{name}.json"))),
        None,
    );
    (editor, pdf_bytes)
}

fn response_json(response: score2ebook_ui::response::Response) -> (u16, Value) {
    let status = response.status;
    let value = serde_json::from_slice(&response.body).unwrap_or(Value::Null);
    (status, value)
}

fn post_json(editor: &mut Editor, path: &str, body: &Value) -> (u16, Value) {
    let bytes = serde_json::to_vec(body).unwrap();
    let response = editor.respond("POST", path, &bytes);
    response_json(response)
}

fn post_text(editor: &mut Editor, path: &str, body: &Value) -> (u16, String) {
    let bytes = serde_json::to_vec(body).unwrap();
    let response = editor.respond("POST", path, &bytes);
    (
        response.status,
        String::from_utf8_lossy(&response.body).into_owned(),
    )
}

fn split_ok(editor: &mut Editor, out_dir: &Path, pages_per_slice: u32) -> Value {
    let (status, value) = post_json(
        editor,
        "/api/split",
        &json!({"out_dir": out_dir, "pages_per_slice": pages_per_slice}),
    );
    assert_eq!(status, 200, "{value}");
    value
}

#[test]
fn split_writes_slices_with_metadata_and_preserves_source_pdf() {
    let dir = tempfile::tempdir().unwrap();
    let (mut editor, _pdf_path, pdf_bytes) = editor_with_pages(dir.path(), 4);
    let meta_before = response_json(editor.respond("GET", "/api/meta", &[])).1;
    let out_dir = dir.path().join("slices");
    let value = split_ok(&mut editor, &out_dir, 2);

    let expected_sha = sha256_hex(&pdf_bytes);
    assert_eq!(value["series_id"], series_id_for(&expected_sha));
    let slices = value["slices"].as_array().unwrap();
    assert_eq!(slices.len(), 2);
    assert_eq!(slices[0]["path"], out_dir.join("book-slice-01.S2E").display().to_string());
    assert_eq!(slices[0]["index"], 1);
    assert_eq!(slices[0]["total"], 2);
    assert_eq!(slices[0]["first_page"], 0);
    assert_eq!(slices[0]["last_page"], 1);
    assert_eq!(slices[0]["overlap_next"], json!({"first_page": 0, "last_page": 1}));
    assert_eq!(
        slices[0]["trailing_section"],
        json!({"page": 0, "title": null, "incomplete": true})
    );
    assert_eq!(slices[1]["path"], out_dir.join("book-slice-02.S2E").display().to_string());
    assert_eq!(slices[1]["index"], 2);
    assert_eq!(slices[1]["total"], 2);
    assert_eq!(slices[1]["first_page"], 0);
    assert_eq!(slices[1]["last_page"], 3);
    assert!(slices[1]["overlap_next"].is_null());
    assert_eq!(slices[1]["trailing_section"]["incomplete"], false);
    assert_eq!(value["warnings"].as_array().unwrap().len(), 0);

    for (position, slice) in slices.iter().enumerate() {
        let path = PathBuf::from(slice["path"].as_str().unwrap());
        assert!(path.exists());
        let (pdf, project) = read_bundle(&path).unwrap();
        assert_eq!(pdf, pdf_bytes);
        let series = project.series.as_ref().unwrap();
        assert_eq!(series.id, value["series_id"].as_str().unwrap());
        assert_eq!(series.index as u64, slice["index"].as_u64().unwrap());
        assert_eq!(series.total, Some(2));
        assert_eq!(series.source.sha256, expected_sha);
        assert_eq!(series.source.byte_size, pdf_bytes.len() as u64);
        assert_eq!(series.source.total_pages, 4);
        assert_eq!(series.language, "es");
        let expected_indices: Vec<u32> = if position == 0 {
            vec![0, 1]
        } else {
            vec![0, 1, 2, 3]
        };
        let indices: Vec<u32> = project.doc.pages.iter().map(|page| page.index).collect();
        assert_eq!(indices, expected_indices);
        if position == 1 {
            assert_eq!(series.previous_bundle.as_deref(), Some("book-slice-01.S2E"));
            assert_eq!(series.overlap_previous, Some(score2ebook_core::series::PageRange {
                first_page: 0,
                last_page: 1,
            }));
        }
    }

    let meta_after = response_json(editor.respond("GET", "/api/meta", &[])).1;
    assert_eq!(meta_after["pages"], meta_before["pages"]);
    assert!(meta_after["series"].is_null());
}

#[test]
fn split_count_start_page_and_previous_chain() {
    let dir = tempfile::tempdir().unwrap();
    let (mut editor, _pdf_path, _pdf_bytes) = editor_with_pages(dir.path(), 4);

    let out_dir = dir.path().join("slices");
    let (status, value) = post_json(
        &mut editor,
        "/api/split",
        &json!({"out_dir": out_dir, "pages_per_slice": 2, "count": 1}),
    );
    assert_eq!(status, 200, "{value}");
    let slices = value["slices"].as_array().unwrap();
    assert_eq!(slices.len(), 1);
    assert_eq!(slices[0]["index"], 1);
    assert!(slices[0]["total"].is_null());
    assert_eq!(slices[0]["first_page"], 0);
    assert_eq!(slices[0]["last_page"], 1);
    let first_path = PathBuf::from(slices[0]["path"].as_str().unwrap());
    let (_pdf, first_project) = read_bundle(&first_path).unwrap();
    assert!(first_project.series.as_ref().unwrap().total.is_none());

    let (status, value) = post_json(
        &mut editor,
        "/api/split",
        &json!({
            "out_dir": out_dir,
            "pages_per_slice": 2,
            "previous": first_path.display().to_string()
        }),
    );
    assert_eq!(status, 200, "{value}");
    let slices = value["slices"].as_array().unwrap();
    assert_eq!(slices.len(), 1);
    assert_eq!(slices[0]["index"], 2);
    assert_eq!(slices[0]["total"], 2);
    assert_eq!(slices[0]["first_page"], 0);
    assert_eq!(slices[0]["last_page"], 3);
    let second_path = PathBuf::from(slices[0]["path"].as_str().unwrap());
    assert_eq!(second_path.file_name().unwrap(), "book-slice-02.S2E");
    let (_pdf, second_project) = read_bundle(&second_path).unwrap();
    let first_series = first_project.series.as_ref().unwrap();
    let second_series = second_project.series.as_ref().unwrap();
    assert_eq!(second_series.id, first_series.id);
    assert_eq!(second_series.created_at, first_series.created_at);
    assert_eq!(second_series.previous_bundle.as_deref(), Some("book-slice-01.S2E"));
    assert_eq!(second_series.overlap_previous, first_series.overlap_next);

    let other_out = dir.path().join("started");
    let (status, value) = post_json(
        &mut editor,
        "/api/split",
        &json!({"out_dir": other_out, "pages_per_slice": 2, "start_page": 1}),
    );
    assert_eq!(status, 200, "{value}");
    let slices = value["slices"].as_array().unwrap();
    assert_eq!(slices[0]["first_page"], 1);
    assert_eq!(slices[0]["last_page"], 2);
    assert_eq!(slices[0]["overlap_next"], json!({"first_page": 1, "last_page": 2}));
}

#[test]
fn split_rejects_slice_sessions_bad_inputs_and_detecting_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let (mut editor, _pdf_path, pdf_bytes) = editor_with_pages(dir.path(), 4);
    let out_dir = dir.path().join("slices");
    let value = split_ok(&mut editor, &out_dir, 2);
    let first_slice = PathBuf::from(value["slices"][0]["path"].as_str().unwrap());
    let (slice_pdf, slice_project) = read_bundle(&first_slice).unwrap();
    assert_eq!(slice_pdf, pdf_bytes);

    let slice_dir = dir.path().join("slice-session");
    std::fs::create_dir_all(&slice_dir).unwrap();
    let slice_bundle = slice_dir.join("slice.S2E");
    write_bundle(&slice_bundle, &slice_pdf, &slice_project).unwrap();
    let mut session = score2ebook_ui::session::Session::open(
        score2ebook_ui::session::SessionRequest {
            source: slice_bundle,
            pages: None,
            project: None,
            output: None,
            overrides: Default::default(),
        },
    )
    .unwrap();
    let (status, text) = post_text(
        session.editor_mut(),
        "/api/split",
        &json!({"out_dir": out_dir, "pages_per_slice": 2}),
    );
    assert_eq!(status, 400);
    assert!(text.contains("already a slice of series"), "{text}");
    assert!(
        text.contains("merge it into a plain project before splitting again"),
        "{text}"
    );

    let mut editor = editor;
    let not_dir = dir.path().join("not-a-directory");
    std::fs::write(&not_dir, b"file").unwrap();
    for (body, expected) in [
        (
            json!({"pages_per_slice": 2}),
            "invalid split request",
        ),
        (
            json!({"out_dir": out_dir}),
            "invalid split request",
        ),
        (
            json!({"out_dir": out_dir, "pages_per_slice": 0}),
            "pages_per_slice must be at least 1",
        ),
        (
            json!({"out_dir": out_dir, "pages_per_slice": 2, "count": 0}),
            "count must be at least 1",
        ),
        (
            json!({"out_dir": not_dir, "pages_per_slice": 2}),
            "out_dir is not a directory",
        ),
        (
            json!({"out_dir": out_dir, "pages_per_slice": 2, "start_page": 99}),
            "start page 99 is outside",
        ),
        (
            json!({
                "out_dir": out_dir,
                "pages_per_slice": 2,
                "start_page": 1,
                "previous": first_slice.display().to_string()
            }),
            "start_page cannot be combined with previous",
        ),
    ] {
        let (status, text) = post_text(&mut editor, "/api/split", &body);
        assert_eq!(status, 400, "{body}");
        assert!(text.contains(expected), "{text} missing {expected}");
    }

    let (detecting_editor, _pdf_path, _pdf_bytes) = editor_with_pages(&dir.path().join("det"), 1);
    let mut detecting_editor = detecting_editor.with_detection(Detection::new(1));
    let (status, text) = post_text(
        &mut detecting_editor,
        "/api/split",
        &json!({"out_dir": out_dir, "pages_per_slice": 1}),
    );
    assert_eq!(status, 409);
    assert_eq!(text, "detection is still running");

    let (status, text) = post_text(
        &mut detecting_editor,
        "/api/merge",
        &json!({"inputs": [first_slice], "out": dir.path().join("out.S2E")}),
    );
    assert_eq!(status, 409);
    assert_eq!(text, "detection is still running");
}

#[test]
fn merge_merges_slices_into_a_plain_bundle_and_journals() {
    let dir = tempfile::tempdir().unwrap();
    let (mut editor, _pdf_path, pdf_bytes) = editor_with_pages(dir.path(), 4);
    let out_dir = dir.path().join("slices");
    let split_body = json!({"out_dir": out_dir, "pages_per_slice": 2});
    let response = editor.respond_as(
        "POST",
        "/api/split",
        serde_json::to_vec(&split_body).unwrap().as_slice(),
        Some("user"),
    );
    let (status, split_value) = response_json(response);
    assert_eq!(status, 200, "{split_value}");
    let events = editor.take_events();
    assert!(
        events.iter().any(|event| event["type"] == "meta-changed"),
        "{events:?}"
    );
    let slices = split_value["slices"].as_array().unwrap();
    let inputs: Vec<String> = slices
        .iter()
        .map(|slice| slice["path"].as_str().unwrap().to_owned())
        .collect();

    let merged = dir.path().join("merged.S2E");
    let merge_body = json!({
        "inputs": [inputs[1], inputs[0]],
        "out": merged.display().to_string()
    });
    let response = editor.respond_as(
        "POST",
        "/api/merge",
        serde_json::to_vec(&merge_body).unwrap().as_slice(),
        Some("user"),
    );
    let (status, merge_value) = response_json(response);
    assert_eq!(status, 200, "{merge_value}");
    assert_eq!(merge_value["path"], merged.display().to_string());
    assert_eq!(merge_value["pages"], 4);
    assert_eq!(merge_value["series_id"], split_value["series_id"]);
    assert_eq!(merge_value["warnings"].as_array().unwrap().len(), 0);
    let events = editor.take_events();
    assert!(
        events.iter().any(|event| event["type"] == "meta-changed"),
        "{events:?}"
    );

    let (merged_pdf, project) = read_bundle(&merged).unwrap();
    assert_eq!(merged_pdf, pdf_bytes);
    assert!(project.series.is_none());
    assert!(project.translation.is_none());
    let indices: Vec<u32> = project.doc.pages.iter().map(|page| page.index).collect();
    assert_eq!(indices, vec![0, 1, 2, 3]);
    assert_eq!(&merged_pdf[..2], b"%P");

    let changes = response_json(
        editor.respond_as("GET", "/api/changes?since=0", &[], Some("other")),
    )
    .1;
    let changes = changes["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0]["kind"], "project.split");
    assert_eq!(changes[0]["summary"], "project split: 2 slice(s)");
    assert_eq!(changes[1]["kind"], "project.merge");
    assert_eq!(changes[1]["summary"], "projects merged: 2 slices");
}

#[test]
fn merge_source_mismatch_warns_and_requires_force() {
    let dir = tempfile::tempdir().unwrap();
    let (mut editor, _pdf_path, pdf_bytes) = editor_with_pages(dir.path(), 4);
    let out_dir = dir.path().join("slices");
    let value = split_ok(&mut editor, &out_dir, 2);
    let slices = value["slices"].as_array().unwrap();
    let first = PathBuf::from(slices[0]["path"].as_str().unwrap());
    let second = PathBuf::from(slices[1]["path"].as_str().unwrap());
    let (_second_pdf, second_project) = read_bundle(&second).unwrap();
    let other_pdf = std::fs::read(
        build_fixture(FixtureKind::ProseOnly).path(),
    )
    .unwrap();
    write_bundle(&second, &other_pdf, &second_project).unwrap();

    let merged = dir.path().join("merged.S2E");
    let body = json!({
        "inputs": [first.display().to_string(), second.display().to_string()],
        "out": merged.display().to_string()
    });
    let (status, text) = post_text(&mut editor, "/api/merge", &body);
    assert_eq!(status, 400, "{text}");
    assert!(text.contains("warning: source PDF differs between"), "{text}");
    assert!(
        text.contains("source PDF mismatch; pass --force to merge with the first slice PDF"),
        "{text}"
    );
    assert!(!merged.exists());

    let forced = json!({
        "inputs": [first.display().to_string(), second.display().to_string()],
        "out": merged.display().to_string(),
        "force": true
    });
    let (status, value) = post_json(&mut editor, "/api/merge", &forced);
    assert_eq!(status, 200, "{value}");
    let warnings = value["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0]
        .as_str()
        .unwrap()
        .contains("warning: source PDF differs between"));
    let (merged_pdf, project) = read_bundle(&merged).unwrap();
    assert_eq!(merged_pdf, pdf_bytes);
    assert!(project.series.is_none());
    assert_eq!(project.doc.pages.len(), 4);
}

#[test]
fn merge_rejects_non_slices_different_series_conflicts_and_bad_output() {
    let dir = tempfile::tempdir().unwrap();
    let (mut editor, _pdf_path, pdf_bytes) = editor_with_pages(dir.path(), 4);
    let plain = dir.path().join("plain.S2E");
    write_bundle(&plain, &pdf_bytes, &editor.project().unwrap()).unwrap();
    let out = dir.path().join("merged.S2E");
    let (status, text) = post_text(
        &mut editor,
        "/api/merge",
        &json!({"inputs": [plain.display().to_string()], "out": out.display().to_string()}),
    );
    assert_eq!(status, 400);
    assert!(
        text.contains("is not a slice bundle (no series metadata); merge expects bundles created by s2e split"),
        "{text}"
    );

    let out_dir = dir.path().join("slices");
    let value = split_ok(&mut editor, &out_dir, 2);
    let slices = value["slices"].as_array().unwrap();
    let first = PathBuf::from(slices[0]["path"].as_str().unwrap());
    let second = PathBuf::from(slices[1]["path"].as_str().unwrap());

    let other_dir = dir.path().join("other");
    let (mut other_editor, _other_pdf) =
        editor_with_fixture(&other_dir, FixtureKind::ProseOnly, "other.pdf");
    let other_split = split_ok(&mut other_editor, &other_dir.join("slices"), 1);
    let other_slice = other_split["slices"][0]["path"].as_str().unwrap().to_owned();
    let (status, text) = post_text(
        &mut editor,
        "/api/merge",
        &json!({
            "inputs": [first.display().to_string(), other_slice],
            "out": out.display().to_string()
        }),
    );
    assert_eq!(status, 400);
    assert!(text.contains("slices belong to different series"), "{text}");

    let (second_pdf, mut second_project) = read_bundle(&second).unwrap();
    second_project.doc.pages[0].review = score2ebook_core::model::ReviewStatus::Visited;
    write_bundle(&second, &second_pdf, &second_project).unwrap();
    let conflict_body = json!({
        "inputs": [first.display().to_string(), second.display().to_string()],
        "out": out.display().to_string()
    });
    let (status, text) = post_text(&mut editor, "/api/merge", &conflict_body);
    assert_eq!(status, 400);
    assert!(
        text.contains("overlapping page 0 differs between slice 1 and slice 2; pass --on-conflict first or --on-conflict last to choose"),
        "{text}"
    );
    let mut resolved = conflict_body.clone();
    resolved["on_conflict"] = json!("first");
    let (status, value) = post_json(&mut editor, "/api/merge", &resolved);
    assert_eq!(status, 200, "{value}");
    assert!(value["warnings"][0]
        .as_str()
        .unwrap()
        .contains("overlap conflict on page 0: keeping slice 1 copy"));

    let (status, text) = post_text(
        &mut editor,
        "/api/merge",
        &json!({
            "inputs": [first.display().to_string()],
            "out": dir.path().join("merged.epub").display().to_string()
        }),
    );
    assert_eq!(status, 400);
    assert_eq!(text, "out must end in .s2e");

    let (status, text) = post_text(
        &mut editor,
        "/api/merge",
        &json!({"inputs": [], "out": out.display().to_string()}),
    );
    assert_eq!(status, 400);
    assert!(text.contains("at least one slice is required"), "{text}");
}
