use std::io::Read;
use std::path::{Path, PathBuf};

use score2ebook_testkit::{build_fixture, FixtureKind};

fn write_fixture_to_dir() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(FixtureKind::WithChords);
    let pdf = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf).unwrap();
    (dir, pdf)
}

#[test]
fn help_lists_every_operation() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(output.status.success());
    let help = String::from_utf8_lossy(&output.stdout);
    for operation in [
        "convert", "edit", "preview", "gui", "bundle", "api", "open", "split", "merge",
    ] {
        assert!(help.contains(operation), "missing {operation}:\n{help}");
    }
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

struct PreviewServer(std::process::Child);

impl Drop for PreviewServer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn epub_entries(path: &Path) -> Vec<(String, Vec<u8>)> {
    let file = std::fs::File::open(path).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    let mut entries = Vec::new();
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).unwrap();
        let name = entry.name().to_owned();
        let mut data = Vec::new();
        entry.read_to_end(&mut data).unwrap();
        entries.push((name, data));
    }
    entries
}

fn http_get(address: &str, path: &str) -> Vec<u8> {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    let mut stream = TcpStream::connect(address).unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    let split = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap();
    response[split + 4..].to_vec()
}

fn load_bundle(path: &std::path::Path) -> score2ebook_core::project::Project {
    score2ebook_core::bundle::read_bundle(path).unwrap().1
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
    let project = dir.path().join("book.S2E");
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
    let loaded = load_bundle(&project);
    let indices: Vec<u32> = loaded.doc.pages.iter().map(|page| page.index).collect();
    assert_eq!(indices, vec![1, 3, 4]);
}

#[test]
fn pages_is_ignored_and_reported_when_reusing_a_project() {
    let (dir, pdf) = write_pages_fixture_to_dir(5);
    let project = dir.path().join("book.S2E");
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

    let loaded = load_bundle(&project);
    let indices: Vec<u32> = loaded.doc.pages.iter().map(|page| page.index).collect();
    assert_eq!(indices, vec![0, 1]);
}

#[test]
fn target_width_flag_changes_the_project_settings() {
    let (dir, pdf) = write_pages_fixture_to_dir(2);
    let project = dir.path().join("book.S2E");
    let out = dir.path().join("book.epub");

    let status = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "convert",
            pdf.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--target-width",
            "800",
            "--screen-height",
            "1200",
            "--project",
            project.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status.success());

    let loaded = load_bundle(&project);
    assert_eq!(loaded.settings.target_width_px, 800);
    assert_eq!(loaded.settings.screen_px_height, 1200);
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
    let child = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "preview",
            pdf.to_str().unwrap(),
            "--pages",
            "1",
            "--port",
            "0",
        ])
        .env("SCORE2EBOOK_CONFIG_DIR", dir.path().join("config"))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut server = PreviewServer(child);

    let mut stdout = BufReader::new(server.0.stdout.take().unwrap());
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
    assert!(response.contains("<title>s2e</title>"), "{response}");

    drop(dir);
}

#[test]
fn preview_serves_crops_at_the_output_width() {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    let dir = tempfile::tempdir().unwrap();
    let fixture = score2ebook_testkit::build_fixture(score2ebook_testkit::FixtureKind::WithChords);
    let pdf = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf).unwrap();

    let child = Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args(["preview", pdf.to_str().unwrap(), "--port", "0"])
        .env("SCORE2EBOOK_CONFIG_DIR", dir.path().join("config"))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut server = PreviewServer(child);

    let mut stdout = BufReader::new(server.0.stdout.take().unwrap());
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    let url = line
        .trim()
        .trim_start_matches("preview: ")
        .trim_end_matches('/');
    let address = url.trim_start_matches("http://");

    let chapter = String::from_utf8(http_get(address, "/epub/ch/1.xhtml")).unwrap();
    let start = chapter
        .find("img/r")
        .expect("chapter should reference a crop");
    let rest = &chapter[start + 4..];
    let end = rest.find(".png").unwrap();
    let id = &rest[..end];

    let png = http_get(address, &format!("/epub/img/{id}.png"));
    let image = image::load_from_memory(&png).unwrap();
    assert_eq!(image.width(), 1400);
}

#[test]
fn reuse_does_not_redetect_and_rebuilds_the_same_book() {
    let (dir, pdf) = write_pages_fixture_to_dir(5);
    let project = dir.path().join("book.S2E");
    let first = dir.path().join("first.epub");

    let status = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "convert",
            pdf.to_str().unwrap(),
            "--out",
            first.to_str().unwrap(),
            "--pages",
            "1-2",
            "--project",
            project.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status.success());

    // No --pages this time: a re-detection would pick up all five pages.
    let second = dir.path().join("second.epub");
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "convert",
            pdf.to_str().unwrap(),
            "--out",
            second.to_str().unwrap(),
            "--reuse",
            "--project",
            project.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status.success());

    let loaded = load_bundle(&project);
    assert_eq!(loaded.doc.pages.len(), 2);
    assert_eq!(epub_entries(&first), epub_entries(&second));

    // A manual edit to the project is what the next reuse exports.
    let mut edited = loaded;
    edited.doc.meta.title = "Edited Title".to_owned();
    score2ebook_core::bundle::write_bundle(&project, &std::fs::read(&pdf).unwrap(), &edited)
        .unwrap();

    let third = dir.path().join("third.epub");
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "convert",
            pdf.to_str().unwrap(),
            "--out",
            third.to_str().unwrap(),
            "--reuse",
            "--project",
            project.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status.success());

    let entries = epub_entries(&third);
    let opf = entries
        .iter()
        .find(|(name, _)| name == "OEBPS/content.opf")
        .expect("EPUB content.opf");
    assert!(
        String::from_utf8_lossy(&opf.1).contains("<dc:title>Edited Title</dc:title>"),
        "reuse ignored the edited project"
    );
    assert_eq!(load_bundle(&project).doc.pages.len(), 2);
}

#[test]
fn convert_writes_a_cbz_and_a_project_file() {
    let (dir, pdf) = write_fixture_to_dir();
    let out = dir.path().join("book.cbz");
    let project = dir.path().join("book.S2E");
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

#[test]
fn the_colour_mode_decides_the_png_type() {
    let (dir, pdf) = write_fixture_to_dir();
    let out = dir.path().join("book.epub");

    let status = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "convert",
            pdf.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
            "--color-mode",
            "srgb",
        ])
        .status()
        .unwrap();
    assert!(status.success());

    let file = std::fs::File::open(&out).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    let mut colour_type = None;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).unwrap();
        if entry.name().starts_with("OEBPS/img/") && entry.name().ends_with(".png") {
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut entry, &mut bytes).unwrap();
            colour_type = Some(bytes[25]);
            break;
        }
    }
    assert_eq!(colour_type, Some(2), "expected an RGB PNG");
}

#[test]
fn convert_accepts_a_bundle() {
    let (dir, pdf) = write_fixture_to_dir();
    let bundle = dir.path().join("book.S2E");
    let base_out = dir.path().join("base.epub");
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "convert",
            pdf.to_str().unwrap(),
            "--out",
            base_out.to_str().unwrap(),
            "--project",
            bundle.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status.success());

    let out = dir.path().join("bundle.epub");
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "convert",
            bundle.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status.success());
    assert!(out.metadata().unwrap().len() > 1000);
}

#[test]
fn edit_without_a_source_rejects_source_flags() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args(["edit", "--out", "book.epub"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("source"));
}

#[test]
fn bundle_packs_the_project_and_the_pdf() {
    use score2ebook_core::bundle::read_bundle;

    let (dir, pdf) = write_fixture_to_dir();
    let source_bundle = dir.path().join("source.S2E");
    let base = dir.path().join("base.epub");
    assert!(std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "convert",
            pdf.to_str().unwrap(),
            "--out",
            base.to_str().unwrap(),
            "--project",
            source_bundle.to_str().unwrap(),
        ])
        .status()
        .unwrap()
        .success());

    let project = read_bundle(&source_bundle).unwrap().1;
    let project_path = dir.path().join("book.json");
    project.save(&project_path).unwrap();

    let bundle = dir.path().join("book.S2E");
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "bundle",
            pdf.to_str().unwrap(),
            "--project",
            project_path.to_str().unwrap(),
            "--reuse",
            "--out",
            bundle.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status.success());

    let (pdf_bytes, packed) = read_bundle(&bundle).unwrap();
    assert_eq!(pdf_bytes, std::fs::read(&pdf).unwrap());
    assert_eq!(packed, project);
}

#[test]
fn bundle_detects_without_a_project_file() {
    use score2ebook_core::bundle::read_bundle;

    let (dir, pdf) = write_fixture_to_dir();
    let bundle = dir.path().join("book.S2E");
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "bundle",
            pdf.to_str().unwrap(),
            "--out",
            bundle.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status.success());
    let (_, project) = read_bundle(&bundle).unwrap();
    assert!(!project.doc.pages.is_empty());
    assert!(!pdf.with_extension("score2ebook.json").exists());
}

#[test]
fn bundle_rejects_a_non_s2e_output() {
    let (dir, pdf) = write_fixture_to_dir();
    let out = dir.path().join("book.zip");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "bundle",
            pdf.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains(".s2e"));
}

#[test]
fn bundle_rejects_a_bundle_source() {
    use score2ebook_core::bundle::write_bundle;
    use score2ebook_core::model::{Document, Meta};
    use score2ebook_core::project::{Project, PROJECT_VERSION};

    let (dir, pdf) = write_fixture_to_dir();
    let bundle = dir.path().join("book.S2E");
    let project = Project {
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
        ui: Default::default(),
        series: None,
        translation: None,
    };
    write_bundle(&bundle, &std::fs::read(&pdf).unwrap(), &project).unwrap();

    let out = dir.path().join("copy.S2E");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args([
            "bundle",
            bundle.to_str().unwrap(),
            "--out",
            out.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("already"));
}

#[test]
fn a_bundle_rejects_a_page_selection() {
    use score2ebook_core::bundle::write_bundle;
    use score2ebook_core::project::{Project, PROJECT_VERSION};

    let (dir, pdf) = write_fixture_to_dir();
    let project = Project {
        version: PROJECT_VERSION,
        doc: score2ebook_core::model::Document {
            source: "book.pdf".to_owned(),
            meta: score2ebook_core::model::Meta {
                title: "Synthetic".to_owned(),
                author: None,
            },
            pages: Vec::new(),
            chapters: Vec::new(),
        },
        settings: Default::default(),
        ui: Default::default(),
        series: None,
        translation: None,
    };
    let bundle = dir.path().join("book.S2E");
    write_bundle(&bundle, &std::fs::read(&pdf).unwrap(), &project).unwrap();

    let config = dir.path().join("config");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args(["edit", bundle.to_str().unwrap(), "--pages", "1-2"])
        .env("SCORE2EBOOK_CONFIG_DIR", &config)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--pages"));
    assert!(
        !config.join("recent.json").exists(),
        "a failed edit must not insert the source into the recent list"
    );
}
