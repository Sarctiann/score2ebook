use std::path::PathBuf;

use score2ebook_testkit::{build_fixture, FixtureKind};

fn write_fixture_to_dir() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(FixtureKind::WithChords);
    let pdf = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf).unwrap();
    (dir, pdf)
}

#[test]
fn convert_writes_an_epub_file() {
    let (dir, pdf) = write_fixture_to_dir();
    let out = dir.path().join("book.epub");
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "convert",
            pdf.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status.success());
    assert!(out.metadata().unwrap().len() > 1000);
}

#[test]
fn both_formats_write_distinct_files() {
    let (dir, pdf) = write_fixture_to_dir();
    let out = dir.path().join("book.epub");

    let status = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "convert",
            pdf.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--format",
            "both",
        ])
        .status()
        .unwrap();

    assert!(status.success());
    let epub = std::fs::read(&out).unwrap();
    let cbz = std::fs::read(dir.path().join("book.cbz")).unwrap();
    assert_ne!(epub, cbz, "the CBZ overwrote the EPUB");
    assert_eq!(&epub[..2], b"PK");
    assert_eq!(&cbz[..2], b"PK");
}

fn write_pages_fixture_to_dir(count: usize) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = score2ebook_testkit::build_pages(count);
    let pdf = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf).unwrap();
    (dir, pdf)
}

#[test]
fn pages_flag_limits_the_project_to_the_selected_pages() {
    let (dir, pdf) = write_pages_fixture_to_dir(5);
    let project = dir.path().join("book.json");
    let out = dir.path().join("book.epub");

    let status = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "convert",
            pdf.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--pages",
            "2,4-5",
            "--project",
            project.to_str().unwrap(),
        ])
        .status()
        .unwrap();

    assert!(status.success());
    let loaded = score2ebook_core::project::Project::load(&project).unwrap();
    let indices: Vec<u32> = loaded.doc.pages.iter().map(|page| page.index).collect();
    assert_eq!(indices, vec![1, 3, 4]);
}

#[test]
fn pages_is_ignored_and_reported_when_reusing_a_project() {
    let (dir, pdf) = write_pages_fixture_to_dir(5);
    let project = dir.path().join("book.json");
    let out = dir.path().join("book.epub");

    let first = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "convert",
            pdf.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--pages",
            "1-2",
            "--project",
            project.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(first.success());

    let second = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "convert",
            pdf.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--pages",
            "5",
            "--project",
            project.to_str().unwrap(),
            "--reuse",
        ])
        .output()
        .unwrap();
    assert!(second.status.success());
    assert!(String::from_utf8_lossy(&second.stderr).contains("--pages"));

    let loaded = score2ebook_core::project::Project::load(&project).unwrap();
    let indices: Vec<u32> = loaded.doc.pages.iter().map(|page| page.index).collect();
    assert_eq!(indices, vec![0, 1]);
}

#[test]
fn pages_flag_rejects_a_page_past_the_end() {
    let (dir, pdf) = write_pages_fixture_to_dir(5);
    let out = dir.path().join("book.epub");

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "convert",
            pdf.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--pages",
            "9",
        ])
        .output()
        .unwrap();

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("9"));
    assert!(!out.exists());
}

#[test]
fn preview_serves_the_shell_over_http() {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpStream;

    let (dir, pdf) = write_pages_fixture_to_dir(2);
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "preview",
            pdf.to_str().unwrap(),
            "--pages",
            "1",
            "--port",
            "0",
        ])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();

    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    assert!(line.starts_with("preview: http://127.0.0.1:"), "{line:?}");
    let url = line
        .trim()
        .trim_start_matches("preview: ")
        .trim_end_matches('/');
    let address = url.trim_start_matches("http://");

    let mut stream = TcpStream::connect(address).unwrap();
    write!(stream, "GET / HTTP/1.1\r\nHost: {address}\r\n\r\n").unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.contains("s2e preview"), "{response}");

    child.kill().unwrap();
    drop(dir);
}

#[test]
fn convert_writes_a_cbz_and_a_project_file() {
    let (dir, pdf) = write_fixture_to_dir();
    let out = dir.path().join("book.cbz");
    let project = dir.path().join("book.score2ebook.json");
    let report = dir.path().join("report.json");

    let status = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "convert",
            pdf.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--format",
            "cbz",
            "--project",
            project.to_str().unwrap(),
            "--report",
            report.to_str().unwrap(),
        ])
        .status()
        .unwrap();

    assert!(status.success());
    assert!(out.exists());
    assert!(project.exists());
    assert!(report.exists());
}
