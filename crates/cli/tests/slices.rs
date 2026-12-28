use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use score2ebook_core::bundle::{read_bundle, write_bundle};
use score2ebook_core::model::{ChapterMark, ColorMode, ReviewStatus};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_core::project::{Project, Settings, UiSettings, PROJECT_VERSION};
use score2ebook_core::series::{series_id_for, sha256_hex};
use score2ebook_testkit::{build_fixture, build_pages, FixtureKind};

fn s2e_cmd() -> Command {
    Command::new(env!("CARGO_BIN_EXE_s2e"))
}

fn run(args: &[&str]) -> Output {
    s2e_cmd().args(args).output().unwrap()
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn synthetic_bundle(
    dir: &Path,
    name: &str,
    page_count: usize,
    chapters: &[(u32, &str)],
) -> (PathBuf, Vec<u8>, Project) {
    let fixture = build_pages(page_count);
    let pdf_bytes = std::fs::read(fixture.path()).unwrap();
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    let mut doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    doc.source = "book.pdf".to_owned();
    doc.chapters = chapters
        .iter()
        .map(|(page, title)| ChapterMark {
            page: *page,
            title: (*title).to_owned(),
        })
        .collect();
    let project = Project {
        version: PROJECT_VERSION,
        doc,
        settings: Settings::default(),
        ui: UiSettings::default(),
        series: None,
        translation: None,
    };
    let path = dir.join(name);
    write_bundle(&path, &pdf_bytes, &project).unwrap();
    (path, pdf_bytes, project)
}

fn split_ok(args: &[&str]) -> String {
    let output = s2e_cmd().arg("split").args(args).output().unwrap();
    assert_success(&output);
    stdout(&output)
}

#[test]
fn help_lists_split_and_merge() {
    let output = run(&["--help"]);
    assert_success(&output);
    let help = stdout(&output);
    for command in ["split", "merge"] {
        assert!(help.contains(command), "missing {command}:\n{help}");
    }
}

#[test]
fn split_bundle_writes_slices_with_series_metadata_and_preserves_pdf() {
    let dir = tempfile::tempdir().unwrap();
    let (input, pdf_bytes, _project) = synthetic_bundle(
        dir.path(),
        "book.S2E",
        6,
        &[(0, "Chapter One"), (3, "Chapter Two")],
    );
    let out_dir = dir.path().join("slices");
    let output = s2e_cmd()
        .args([
            "split",
            input.to_str().unwrap(),
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--pages-per-slice",
            "3",
        ])
        .output()
        .unwrap();
    assert_success(&output);
    let text = stdout(&output);
    let first_path = out_dir.join("book-slice-01.S2E");
    let second_path = out_dir.join("book-slice-02.S2E");
    assert!(
        text.contains(&format!(
            "wrote {} (slice 1/2, pages 1-3)",
            first_path.display()
        )),
        "{text}"
    );
    assert!(
        text.contains(&format!(
            "wrote {} (slice 2/2, pages 4-6)",
            second_path.display()
        )),
        "{text}"
    );

    let expected_sha = sha256_hex(&pdf_bytes);
    let (first_pdf, first) = read_bundle(&first_path).unwrap();
    assert_eq!(first_pdf, pdf_bytes);
    let first_series = first.series.as_ref().unwrap();
    assert_eq!(first_series.id, series_id_for(&expected_sha));
    assert_eq!(first_series.index, 1);
    assert_eq!(first_series.total, Some(2));
    assert_eq!(first_series.parent_bundle, "book.S2E");
    assert_eq!(first_series.source.sha256, expected_sha);
    assert_eq!(first_series.source.byte_size, pdf_bytes.len() as u64);
    assert_eq!(first_series.source.total_pages, 6);
    assert_eq!(first_series.first_page, 0);
    assert_eq!(first_series.last_page, 2);
    assert_eq!(first_series.overlap_next, None);
    let trailing = first_series.trailing_section.as_ref().unwrap();
    assert_eq!(trailing.page, 0);
    assert_eq!(trailing.title.as_deref(), Some("Chapter One"));
    assert!(!trailing.incomplete);
    let indices: Vec<u32> = first.doc.pages.iter().map(|page| page.index).collect();
    assert_eq!(indices, vec![0, 1, 2]);

    let (second_pdf, second) = read_bundle(&second_path).unwrap();
    assert_eq!(second_pdf, pdf_bytes);
    let second_series = second.series.as_ref().unwrap();
    assert_eq!(second_series.index, 2);
    assert_eq!(second_series.total, Some(2));
    assert_eq!(second_series.previous_bundle.as_deref(), Some("book-slice-01.S2E"));
    assert_eq!(second_series.first_page, 3);
    assert_eq!(second_series.last_page, 5);
}

#[test]
fn split_count_and_previous_continue_from_overlap_and_note_trailing_section() {
    let dir = tempfile::tempdir().unwrap();
    let (input, pdf_bytes, _project) = synthetic_bundle(
        dir.path(),
        "book.S2E",
        6,
        &[(0, "Chapter One")],
    );
    let out_dir = dir.path().join("slices");
    let first_out = s2e_cmd()
        .args([
            "split",
            input.to_str().unwrap(),
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--pages-per-slice",
            "2",
            "--count",
            "1",
        ])
        .output()
        .unwrap();
    assert_success(&first_out);
    let text = stdout(&first_out);
    let first_path = out_dir.join("book-slice-01.S2E");
    assert!(
        text.contains(&format!(
            "wrote {} (slice 1/?, pages 1-2)",
            first_path.display()
        )),
        "{text}"
    );
    assert!(
        text.contains(
            "note: slice 1 ends inside section \"Chapter One\" starting at page 1; next slice starts there"
        ),
        "{text}"
    );

    let (_first_pdf, first) = read_bundle(&first_path).unwrap();
    let first_series = first.series.as_ref().unwrap();
    assert_eq!(first_series.total, None);
    assert_eq!(first_series.index, 1);
    assert_eq!(first_series.first_page, 0);
    assert_eq!(first_series.last_page, 1);
    let overlap = first_series.overlap_next.unwrap();
    assert_eq!((overlap.first_page, overlap.last_page), (0, 1));
    assert!(first_series.trailing_section.as_ref().unwrap().incomplete);

    let second_out = s2e_cmd()
        .args([
            "split",
            input.to_str().unwrap(),
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--pages-per-slice",
            "2",
            "--previous",
            first_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_success(&second_out);
    let text = stdout(&second_out);
    let second_path = out_dir.join("book-slice-02.S2E");
    assert!(
        text.contains(&format!(
            "wrote {} (slice 2/2, pages 1-6)",
            second_path.display()
        )),
        "{text}"
    );
    let (second_pdf, second) = read_bundle(&second_path).unwrap();
    assert_eq!(second_pdf, pdf_bytes);
    let second_series = second.series.as_ref().unwrap();
    assert_eq!(second_series.id, first_series.id);
    assert_eq!(second_series.index, 2);
    assert_eq!(second_series.total, Some(2));
    assert_eq!(second_series.previous_bundle.as_deref(), Some("book-slice-01.S2E"));
    assert_eq!(second_series.first_page, 0);
    assert_eq!(second_series.last_page, 5);
    assert_eq!(second_series.overlap_previous, Some(overlap));
    assert_eq!(second_series.created_at, first_series.created_at);
}

#[test]
fn split_rejects_pages_on_bundle_slices_and_bad_values_with_exact_messages() {
    let dir = tempfile::tempdir().unwrap();
    let (input, _pdf_bytes, _project) = synthetic_bundle(
        dir.path(),
        "book.S2E",
        6,
        &[(0, "Chapter One")],
    );
    let out_dir = dir.path().join("slices");

    let output = s2e_cmd()
        .args([
            "split",
            input.to_str().unwrap(),
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--pages-per-slice",
            "2",
            "--pages",
            "1-2",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(stderr(&output).contains("error: --pages is not used with a .S2E bundle"));

    let output = s2e_cmd()
        .args([
            "split",
            input.to_str().unwrap(),
            "--pages-per-slice",
            "2",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(stderr(&output).contains("error: --out-dir is required"));

    let output = s2e_cmd()
        .args([
            "split",
            input.to_str().unwrap(),
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--pages-per-slice",
            "0",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(stderr(&output).contains("error: --pages-per-slice must be at least 1"));

    let output = s2e_cmd()
        .args([
            "split",
            input.to_str().unwrap(),
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--pages-per-slice",
            "2",
            "--count",
            "0",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(stderr(&output).contains("error: --count must be at least 1"));

    for page in ["0", "7"] {
        let output = s2e_cmd()
            .args([
                "split",
                input.to_str().unwrap(),
                "--out-dir",
                out_dir.to_str().unwrap(),
                "--pages-per-slice",
                "2",
                "--start-page",
                page,
            ])
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(
            stderr(&output).contains(
                "error: --start-page is 1-based and must be between 1 and 6"
            ),
            "{}",
            stderr(&output)
        );
    }

    split_ok(&[
        input.to_str().unwrap(),
        "--out-dir",
        out_dir.to_str().unwrap(),
        "--pages-per-slice",
        "2",
    ]);
    let first_slice = out_dir.join("book-slice-01.S2E");
    let output = s2e_cmd()
        .args([
            "split",
            input.to_str().unwrap(),
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--pages-per-slice",
            "2",
            "--start-page",
            "1",
            "--previous",
            first_slice.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(stderr(&output).contains("error: --start-page cannot be combined with --previous"));

    let (_slice_pdf, slice_project) = read_bundle(&first_slice).unwrap();
    let slice_id = slice_project.series.as_ref().unwrap().id.clone();
    let output = s2e_cmd()
        .args([
            "split",
            first_slice.to_str().unwrap(),
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--pages-per-slice",
            "2",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(stderr(&output).contains(&format!(
        "error: {} is already a slice of series {slice_id}; merge it into a plain project before splitting again",
        first_slice.display()
    )));

    let (plain, _pdf, _project) = synthetic_bundle(dir.path(), "plain.S2E", 6, &[]);
    let output = s2e_cmd()
        .args([
            "split",
            input.to_str().unwrap(),
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--pages-per-slice",
            "2",
            "--previous",
            plain.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(stderr(&output).contains(&format!(
        "error: --previous {} is not a slice bundle (no series metadata)",
        plain.display()
    )));

    let (slice_pdf, mut wrong_series) = read_bundle(&first_slice).unwrap();
    wrong_series.series.as_mut().unwrap().id = "s2e-0000000000000000".to_owned();
    let wrong_series_path = dir.path().join("wrong-series.S2E");
    write_bundle(&wrong_series_path, &slice_pdf, &wrong_series).unwrap();
    let output = s2e_cmd()
        .args([
            "split",
            input.to_str().unwrap(),
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--pages-per-slice",
            "2",
            "--previous",
            wrong_series_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let expected_id = series_id_for(&sha256_hex(&slice_pdf));
    assert!(
        stderr(&output).contains(&format!(
            "error: --previous {} belongs to series s2e-0000000000000000, expected {expected_id}",
            wrong_series_path.display()
        )),
        "{}",
        stderr(&output)
    );

    let (slice_pdf, mut wrong_source) = read_bundle(&first_slice).unwrap();
    let input_sha = sha256_hex(&slice_pdf);
    wrong_source.series.as_mut().unwrap().source.sha256 = "deadbeef".to_owned();
    let wrong_source_path = dir.path().join("wrong-source.S2E");
    write_bundle(&wrong_source_path, &slice_pdf, &wrong_source).unwrap();
    let output = s2e_cmd()
        .args([
            "split",
            input.to_str().unwrap(),
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--pages-per-slice",
            "2",
            "--previous",
            wrong_source_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains(&format!(
            "error: --previous source PDF does not match the input (sha256 deadbeef vs {input_sha})"
        )),
        "{}",
        stderr(&output)
    );
}

#[test]
fn split_pdf_runs_detection_with_overrides_and_slice_converts_to_epub() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_pages(3);
    let pdf = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf).unwrap();
    let pdf_bytes = std::fs::read(&pdf).unwrap();
    let out_dir = dir.path().join("slices");

    let output = s2e_cmd()
        .args([
            "split",
            pdf.to_str().unwrap(),
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--pages-per-slice",
            "2",
            "--dpi",
            "150",
            "--target-width",
            "900",
            "--screen-height",
            "1200",
            "--color-mode",
            "srgb",
        ])
        .output()
        .unwrap();
    assert_success(&output);
    let first_path = out_dir.join("book-slice-01.S2E");
    assert!(first_path.is_file());
    let (slice_pdf, project) = read_bundle(&first_path).unwrap();
    assert_eq!(slice_pdf, pdf_bytes);
    let series = project.series.as_ref().unwrap();
    assert_eq!(series.parent_bundle, "book.pdf");
    assert_eq!(series.source.total_pages, 3);
    assert_eq!(series.source.sha256, sha256_hex(&pdf_bytes));
    assert_eq!(project.settings.dpi, 150.0);
    assert_eq!(project.settings.target_width_px, 900);
    assert_eq!(project.settings.screen_px_height, 1200);
    assert_eq!(project.settings.color_mode, ColorMode::Srgb);
    let indices: Vec<u32> = project.doc.pages.iter().map(|page| page.index).collect();
    assert_eq!(indices, vec![0, 1]);

    let epub = dir.path().join("slice.epub");
    let output = s2e_cmd()
        .args([
            "convert",
            first_path.to_str().unwrap(),
            "--out",
            epub.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_success(&output);
    assert!(epub.metadata().unwrap().len() > 1000);
}

#[test]
fn merge_reconstructs_plain_bundle_dedups_overlaps_and_sorts_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let (input, pdf_bytes, _project) = synthetic_bundle(
        dir.path(),
        "book.S2E",
        6,
        &[(0, "Chapter One")],
    );
    let out_dir = dir.path().join("slices");
    split_ok(&[
        input.to_str().unwrap(),
        "--out-dir",
        out_dir.to_str().unwrap(),
        "--pages-per-slice",
        "2",
    ]);
    let first = out_dir.join("book-slice-01.S2E");
    let second = out_dir.join("book-slice-02.S2E");
    let merged = dir.path().join("merged.S2E");
    let output = s2e_cmd()
        .args([
            "merge",
            second.to_str().unwrap(),
            first.to_str().unwrap(),
            "--out",
            merged.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_success(&output);
    assert!(
        stdout(&output).contains(&format!(
            "merged 2 slices into {} (6 pages)",
            merged.display()
        )),
        "{}",
        stdout(&output)
    );
    let (merged_pdf, project) = read_bundle(&merged).unwrap();
    assert_eq!(merged_pdf, pdf_bytes);
    assert!(project.series.is_none());
    let indices: Vec<u32> = project.doc.pages.iter().map(|page| page.index).collect();
    assert_eq!(indices, vec![0, 1, 2, 3, 4, 5]);
}

#[test]
fn merge_overlap_conflict_policies_and_source_pdf_force() {
    let dir = tempfile::tempdir().unwrap();
    let (input, pdf_bytes, _project) = synthetic_bundle(
        dir.path(),
        "book.S2E",
        6,
        &[(0, "Chapter One")],
    );
    let out_dir = dir.path().join("slices");
    split_ok(&[
        input.to_str().unwrap(),
        "--out-dir",
        out_dir.to_str().unwrap(),
        "--pages-per-slice",
        "2",
        "--count",
        "1",
    ]);
    let first = out_dir.join("book-slice-01.S2E");
    split_ok(&[
        input.to_str().unwrap(),
        "--out-dir",
        out_dir.to_str().unwrap(),
        "--pages-per-slice",
        "2",
        "--previous",
        first.to_str().unwrap(),
    ]);
    let second = out_dir.join("book-slice-02.S2E");
    let (second_pdf, mut second_project) = read_bundle(&second).unwrap();
    second_project.doc.pages[0].review = ReviewStatus::Visited;
    write_bundle(&second, &second_pdf, &second_project).unwrap();

    let merged = dir.path().join("merged.S2E");
    let output = s2e_cmd()
        .args([
            "merge",
            first.to_str().unwrap(),
            second.to_str().unwrap(),
            "--out",
            merged.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains(
            "error: overlapping page 0 differs between slice 1 and slice 2; pass --on-conflict first or --on-conflict last to choose"
        ),
        "{}",
        stderr(&output)
    );
    assert!(!merged.exists());

    let output = s2e_cmd()
        .args([
            "merge",
            first.to_str().unwrap(),
            second.to_str().unwrap(),
            "--out",
            merged.to_str().unwrap(),
            "--on-conflict",
            "first",
        ])
        .output()
        .unwrap();
    assert_success(&output);
    assert!(
        stderr(&output).contains("warning: overlap conflict on page 0: keeping slice 1 copy"),
        "{}",
        stderr(&output)
    );
    let (_pdf, project) = read_bundle(&merged).unwrap();
    assert_eq!(project.doc.pages[0].review, ReviewStatus::Pending);

    let output = s2e_cmd()
        .args([
            "merge",
            first.to_str().unwrap(),
            second.to_str().unwrap(),
            "--out",
            merged.to_str().unwrap(),
            "--on-conflict",
            "last",
        ])
        .output()
        .unwrap();
    assert_success(&output);
    assert!(
        stderr(&output).contains("warning: overlap conflict on page 0: keeping slice 2 copy"),
        "{}",
        stderr(&output)
    );
    let (_pdf, project) = read_bundle(&merged).unwrap();
    assert_eq!(project.doc.pages[0].review, ReviewStatus::Visited);

    let other_pdf = std::fs::read(build_fixture(FixtureKind::ProseOnly).path()).unwrap();
    let (_pdf, fixed_second) = read_bundle(&second).unwrap();
    write_bundle(&second, &other_pdf, &fixed_second).unwrap();
    let diff_out = dir.path().join("diff.S2E");
    let output = s2e_cmd()
        .args([
            "merge",
            first.to_str().unwrap(),
            second.to_str().unwrap(),
            "--out",
            diff_out.to_str().unwrap(),
            "--on-conflict",
            "first",
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let text = stderr(&output);
    assert!(
        text.contains(&format!(
            "warning: source PDF differs between {} (sha256 {}) and {} (sha256 {})",
            first.display(),
            sha256_hex(&pdf_bytes),
            second.display(),
            sha256_hex(&other_pdf)
        )),
        "{text}"
    );
    assert!(
        text.contains("error: source PDF mismatch; pass --force to merge with the first slice PDF"),
        "{text}"
    );
    assert!(!diff_out.exists());

    let output = s2e_cmd()
        .args([
            "merge",
            first.to_str().unwrap(),
            second.to_str().unwrap(),
            "--out",
            diff_out.to_str().unwrap(),
            "--on-conflict",
            "first",
            "--force",
        ])
        .output()
        .unwrap();
    assert_success(&output);
    assert!(stderr(&output).contains("warning: source PDF differs between"));
    let (merged_pdf, project) = read_bundle(&diff_out).unwrap();
    assert_eq!(merged_pdf, pdf_bytes);
    assert!(project.series.is_none());
}

#[test]
fn merge_rejects_non_slices_series_language_mix_and_bad_output() {
    let dir = tempfile::tempdir().unwrap();
    let (input, _pdf_bytes, _project) = synthetic_bundle(
        dir.path(),
        "book.S2E",
        4,
        &[(0, "Chapter One")],
    );
    let out_dir = dir.path().join("slices");
    split_ok(&[
        input.to_str().unwrap(),
        "--out-dir",
        out_dir.to_str().unwrap(),
        "--pages-per-slice",
        "2",
    ]);
    let first = out_dir.join("book-slice-01.S2E");
    let second = out_dir.join("book-slice-02.S2E");
    let out = dir.path().join("merged.S2E");

    let output = s2e_cmd()
        .args([
            "merge",
            input.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains(&format!(
            "error: {} is not a slice bundle (no series metadata); merge expects bundles created by s2e split",
            input.display()
        )),
        "{}",
        stderr(&output)
    );

    let output = s2e_cmd()
        .args([
            "merge",
            first.to_str().unwrap(),
            "--out",
            dir.path().join("merged.epub").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(stderr(&output).contains("error: --out must end in .s2e"), "{}", stderr(&output));

    let (_other_bundle, other_bytes, _other_project) =
        synthetic_bundle(dir.path(), "other.S2E", 3, &[]);
    let (_, mut other_slice) = read_bundle(&first).unwrap();
    other_slice.series = Some({
        let mut series = read_bundle(&first).unwrap().1.series.unwrap();
        series.source.sha256 = sha256_hex(&other_bytes);
        series.id = series_id_for(&series.source.sha256);
        series
    });
    let other_slice_path = dir.path().join("other-slice.S2E");
    write_bundle(&other_slice_path, &other_bytes, &other_slice).unwrap();
    let output = s2e_cmd()
        .args([
            "merge",
            first.to_str().unwrap(),
            other_slice_path.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("error: slices belong to different series"),
        "{}",
        stderr(&output)
    );

    let (second_pdf, mut language_project) = read_bundle(&second).unwrap();
    language_project.settings.language = "en".to_owned();
    language_project.series.as_mut().unwrap().language = "en".to_owned();
    write_bundle(&second, &second_pdf, &language_project).unwrap();
    let output = s2e_cmd()
        .args([
            "merge",
            first.to_str().unwrap(),
            second.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("error: slices have different languages (es and en)"),
        "{}",
        stderr(&output)
    );
}
