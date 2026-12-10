//! A box whose OCR finds nothing gets one empty block to type into.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;

use score2ebook_core::model::*;
use score2ebook_core::ocr;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_core::textbox::regroup;
use score2ebook_testkit::build_scanned_fixture;

fn silent_tesseract() -> tempfile::TempDir {
    // CI exports the real sidecar, and `resolve` prefers it over `configure`.
    std::env::remove_var("S2E_TESSERACT");
    std::env::remove_var("S2E_TESSDATA");
    let temp = tempfile::tempdir().unwrap();
    let tool = temp.path().join("tool");
    std::fs::create_dir_all(tool.join("bin")).unwrap();
    std::fs::create_dir_all(tool.join("tessdata")).unwrap();
    let script = tool.join("bin").join("tesseract");
    std::fs::write(
        &script,
        "#!/bin/sh\ncat > /dev/null\nprintf 'level\\tpage_num\\tblock_num\\tpar_num\\tline_num\\tword_num\\tleft\\ttop\\twidth\\theight\\tconf\\ttext\\n'\n",
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    ocr::configure(tool);
    temp
}

#[test]
fn an_empty_ocr_result_creates_one_empty_block() {
    let _tool = silent_tesseract();
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_scanned_fixture();
    let path = dir.path().join("scan.pdf");
    std::fs::copy(fixture.path(), &path).unwrap();
    let pdf = PdfDoc::open(&path).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let rect = Rect::new(40.0, 90.0, 400.0, 140.0);
    let mut page = doc.pages[0].clone();
    page.text.clear();
    page.absorbed.clear();

    let group = regroup(&pdf, &mut page, rect).unwrap();

    assert!(group.empty, "{group:?}");
    assert_eq!(page.text.len(), 1);
    assert!(page.text[0].text.is_empty());
    assert_eq!(page.text[0].rect, rect);
    assert_eq!(page.text[0].kind, BlockKind::Prose);
}
