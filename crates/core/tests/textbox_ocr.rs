//! The deep scan: two passes, upscaling, and word coordinates in page points.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;

use score2ebook_core::model::*;
use score2ebook_core::ocr;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_core::textbox::regroup;
use score2ebook_testkit::build_scanned_fixture;

/// A fake tesseract: the `--psm 6` pass returns one word, every other pass
/// prints only the TSV header. Every invocation appends its arguments.
/// Configured once per process: `ocr::configure` is a `OnceLock`.
fn fake() -> &'static (tempfile::TempDir, std::path::PathBuf) {
    static FAKE: std::sync::OnceLock<(tempfile::TempDir, std::path::PathBuf)> =
        std::sync::OnceLock::new();
    FAKE.get_or_init(fake_tesseract)
}

fn fake_tesseract() -> (tempfile::TempDir, std::path::PathBuf) {
    // CI exports the real sidecar, and `resolve` prefers it over `configure`.
    std::env::remove_var("S2E_TESSERACT");
    std::env::remove_var("S2E_TESSDATA");
    let temp = tempfile::tempdir().unwrap();
    let tool = temp.path().join("tool");
    std::fs::create_dir_all(tool.join("bin")).unwrap();
    std::fs::create_dir_all(tool.join("tessdata")).unwrap();
    let args_file = temp.path().join("args.txt");
    let script = tool.join("bin").join("tesseract");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\ncat > /dev/null\n\
             printf 'level\\tpage_num\\tblock_num\\tpar_num\\tline_num\\tword_num\\tleft\\ttop\\twidth\\theight\\tconf\\ttext\\n'\n\
             case \" $* \" in\n  *' --psm 6 '*) printf '5\\t1\\t1\\t1\\t1\\t1\\t10\\t20\\t60\\t20\\t95.0\\thola\\n' ;;\nesac\n",
            args_file.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    ocr::configure(tool);
    (temp, args_file)
}

fn scanned() -> (tempfile::TempDir, PdfDoc, Document) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_scanned_fixture();
    let path = dir.path().join("scan.pdf");
    std::fs::copy(fixture.path(), &path).unwrap();
    let pdf = PdfDoc::open(&path).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    (dir, pdf, doc)
}

#[test]
fn the_scan_box_runs_two_passes_and_keeps_the_richer_one() {
    let (_tool, args_file) = fake();
    let (_dir, pdf, doc) = scanned();

    // No block owns the area, so the box is a free scan.
    let mut page = doc.pages[0].clone();
    page.text.clear();
    page.absorbed.clear();
    let group = regroup(&pdf, &mut page, Rect::new(40.0, 90.0, 400.0, 140.0)).unwrap();

    assert!(group.first.is_some(), "{group:?}");
    assert_eq!(page.text.len(), 1);
    assert_eq!(page.text[0].text, "hola");
    let args = std::fs::read_to_string(args_file).unwrap();
    assert!(args.contains("--psm\n6\n"), "{args}");
    assert!(args.contains("--psm\n3\n"), "{args}");
    let dpi = score2ebook_core::scan::image_dpi(&pdf, 0).unwrap();
    assert!(
        args.contains(&format!("--dpi\n{:.0}\n", dpi * 2.0)),
        "{args}"
    );

    // The crop starts at the pixel box of the rectangle and is doubled, so the
    // fake word at (10, 20) px of the crop sits at origin + pixel / scale.
    let native = dpi / 72.0;
    let origin_x = (40.0 * native).floor() / native;
    let origin_y = (90.0 * native).floor() / native;
    let doubled = native * 2.0;
    assert!(
        (page.text[0].rect.x0 - (origin_x + 10.0 / doubled)).abs() < 0.1,
        "{:?}",
        page.text[0].rect
    );
    assert!(
        (page.text[0].rect.y0 - (origin_y + 20.0 / doubled)).abs() < 0.1,
        "{:?}",
        page.text[0].rect
    );
}
