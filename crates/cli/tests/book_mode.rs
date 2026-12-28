use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use score2ebook_core::bundle::{read_bundle, write_bundle};
use score2ebook_core::model::RegionKind;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_core::project::{DetectionMode, Project, Settings, UiSettings, PROJECT_VERSION};
use score2ebook_testkit::{build_fixture, build_pages, FixtureKind};
use serde_json::json;

fn fixture(kind: FixtureKind) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let source = build_fixture(kind);
    let pdf = dir.path().join("book.pdf");
    std::fs::copy(source.path(), &pdf).unwrap();
    (dir, pdf)
}

fn s2e(dir: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_s2e"));
    command.env("SCORE2EBOOK_CONFIG_DIR", dir.join("config"));
    command
}

fn run(dir: &Path, args: &[&str]) -> Output {
    s2e(dir).args(args).output().unwrap()
}

fn run_strings(dir: &Path, args: &[String]) -> Output {
    s2e(dir).args(args).output().unwrap()
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn serialized_mode(project: &Project) -> serde_json::Value {
    serde_json::to_value(project.settings.detection_mode).unwrap()
}

#[test]
fn help_lists_mode_for_detecting_commands() {
    let dir = tempfile::tempdir().unwrap();
    for command in ["convert", "bundle", "edit", "api", "split"] {
        let output = run(dir.path(), &[command, "--help"]);
        assert_success(&output);
        let help = String::from_utf8_lossy(&output.stdout);
        assert!(help.contains("--mode"), "{command} help:\n{help}");
    }
}

#[test]
fn mode_book_detects_prose_fixture_and_persists_book() {
    let (dir, pdf) = fixture(FixtureKind::BookProse);
    let out = dir.path().join("book.epub");
    let project = dir.path().join("book.S2E");
    let output = run(
        dir.path(),
        &[
            "convert",
            pdf.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--project",
            project.to_str().unwrap(),
            "--mode",
            "book",
        ],
    );
    assert_success(&output);
    assert!(out.exists());

    let (_pdf, loaded) = read_bundle(&project).unwrap();
    assert_eq!(loaded.settings.detection_mode, DetectionMode::Book);
    assert_eq!(serialized_mode(&loaded), json!("book"));
    assert!(loaded
        .doc
        .pages
        .iter()
        .flat_map(|page| page.regions.iter())
        .all(|region| region.kind != RegionKind::Score));
}

#[test]
fn auto_mode_stores_resolved_mode() {
    for (kind, expected, label) in [
        (FixtureKind::BookProse, DetectionMode::Book, "book"),
        (FixtureKind::MusicStaves, DetectionMode::Music, "music"),
    ] {
        let (dir, pdf) = fixture(kind);
        let out = dir.path().join("book.epub");
        let project = dir.path().join("book.S2E");
        let output = run(
            dir.path(),
            &[
                "convert",
                pdf.to_str().unwrap(),
                "--out",
                out.to_str().unwrap(),
                "--project",
                project.to_str().unwrap(),
            ],
        );
        assert_success(&output);
        let (_pdf, loaded) = read_bundle(&project).unwrap();
        assert_eq!(loaded.settings.detection_mode, expected);
        assert_eq!(serialized_mode(&loaded), json!(label));
    }
}

fn synthetic_bundle(dir: &Path) -> PathBuf {
    let source = build_fixture(FixtureKind::BookProse);
    let pdf_bytes = std::fs::read(source.path()).unwrap();
    let pdf = PdfDoc::open(source.path()).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let project = Project {
        version: PROJECT_VERSION,
        doc,
        settings: Settings::default(),
        ui: UiSettings::default(),
        series: None,
        translation: None,
    };
    let bundle = dir.join("book.S2E");
    write_bundle(&bundle, &pdf_bytes, &project).unwrap();
    bundle
}

#[test]
fn mode_is_rejected_for_s2e_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let bundle = synthetic_bundle(dir.path());
    let bundle_arg = bundle.to_str().unwrap();
    let out_epub = dir.path().join("out.epub");
    let out_s2e = dir.path().join("out.S2E");
    let out_dir = dir.path().join("slices");

    let cases: Vec<Vec<String>> = vec![
        vec![
            "convert".to_owned(),
            bundle_arg.to_owned(),
            "--out".to_owned(),
            out_epub.display().to_string(),
            "--mode".to_owned(),
            "book".to_owned(),
        ],
        vec![
            "bundle".to_owned(),
            bundle_arg.to_owned(),
            "--out".to_owned(),
            out_s2e.display().to_string(),
            "--mode".to_owned(),
            "book".to_owned(),
        ],
        vec![
            "edit".to_owned(),
            bundle_arg.to_owned(),
            "--out".to_owned(),
            out_epub.display().to_string(),
            "--mode".to_owned(),
            "book".to_owned(),
        ],
        vec![
            "api".to_owned(),
            "--source".to_owned(),
            bundle_arg.to_owned(),
            "--method".to_owned(),
            "GET".to_owned(),
            "--path".to_owned(),
            "/api/meta".to_owned(),
            "--mode".to_owned(),
            "book".to_owned(),
        ],
        vec![
            "split".to_owned(),
            bundle_arg.to_owned(),
            "--out-dir".to_owned(),
            out_dir.display().to_string(),
            "--pages-per-slice".to_owned(),
            "1".to_owned(),
            "--mode".to_owned(),
            "book".to_owned(),
        ],
    ];

    for args in cases {
        let output = run_strings(dir.path(), &args);
        assert!(
            !output.status.success(),
            "{args:?} should be rejected:\n{}",
            String::from_utf8_lossy(&output.stdout)
        );
        assert!(
            stderr(&output).contains("--mode is not used with a .S2E bundle"),
            "{args:?} stderr:\n{}",
            stderr(&output)
        );
    }
}

#[test]
fn split_inherits_book_mode_and_slices_keep_it() {
    let dir = tempfile::tempdir().unwrap();
    let source = build_pages(2);
    let pdf = dir.path().join("book.pdf");
    std::fs::copy(source.path(), &pdf).unwrap();
    let out = dir.path().join("book.epub");
    let bundle = dir.path().join("book.S2E");
    let output = run(
        dir.path(),
        &[
            "convert",
            pdf.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--project",
            bundle.to_str().unwrap(),
            "--mode",
            "book",
        ],
    );
    assert_success(&output);
    let (_pdf, parent) = read_bundle(&bundle).unwrap();
    assert_eq!(parent.settings.detection_mode, DetectionMode::Book);

    let out_dir = dir.path().join("slices");
    let output = run(
        dir.path(),
        &[
            "split",
            bundle.to_str().unwrap(),
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--pages-per-slice",
            "1",
        ],
    );
    assert_success(&output);

    let mut slices = Vec::new();
    for entry in std::fs::read_dir(&out_dir).unwrap() {
        slices.push(entry.unwrap().path());
    }
    slices.sort();
    assert_eq!(slices.len(), 2);
    for slice in slices {
        let (_pdf, project) = read_bundle(&slice).unwrap();
        assert_eq!(project.settings.detection_mode, DetectionMode::Book);
        assert_eq!(serialized_mode(&project), json!("book"));
    }
}
