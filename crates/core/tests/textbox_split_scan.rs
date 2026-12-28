//! Splitting a scanned block at the box: the lines inside move to the group,
//! the rest rebuilds the original block.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;

use score2ebook_core::model::*;
use score2ebook_core::ocr;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::textbox::regroup;
use score2ebook_testkit::build_scanned_fixture;

/// A fake tesseract: psm 6 returns two words, one above the other; every other
/// pass returns the header only.
fn fake_tesseract() -> tempfile::TempDir {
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
        "#!/bin/sh\ncat > /dev/null\n\
         printf 'level\\tpage_num\\tblock_num\\tpar_num\\tline_num\\tword_num\\tleft\\ttop\\twidth\\theight\\tconf\\ttext\\n'\n\
         case \" $* \" in\n\
           *' --psm 6 '*) printf '5\\t1\\t1\\t1\\t1\\t1\\t10\\t20\\t60\\t20\\t95.0\\tuno\\n';\n\
                          printf '5\\t1\\t1\\t1\\t2\\t1\\t10\\t166\\t60\\t20\\t95.0\\tdos\\n' ;;\n\
         esac\n",
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    ocr::configure(tool);
    temp
}

fn scanned_page() -> Page {
    Page {
        index: 0,
        size: (595.0, 842.0),
        kind: PageKind::Scanned,
        columns: Vec::new(),
        text: vec![TextBlock {
            id: 1,
            rect: Rect::new(40.0, 90.0, 400.0, 140.0),
            text: "viejo texto".to_owned(),
            kind: BlockKind::Prose,
            translation: None,
        }],
        systems: Vec::new(),
        regions: Vec::new(),
        absorbed_blocks: 0,
        absorbed: Vec::new(),
        skew_deg: 0.0,
        findings: Vec::new(),
        review: ReviewStatus::Pending,
        flow: None,
        translation: None,
        text_repair: None,
    }
}

#[test]
fn a_box_over_the_top_of_a_scan_block_keeps_the_rest() {
    let _tool = fake_tesseract();
    let fixture = build_scanned_fixture();
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    let mut page = scanned_page();

    // The box covers the first line only (the block runs from 90 to 140 pt).
    let group = regroup(&pdf, &mut page, Rect::new(40.0, 90.0, 400.0, 110.0)).unwrap();

    assert_eq!(group.split, 1, "{group:?}");
    assert_eq!(group.merged, 0);
    assert!(group.first.is_some());
    let texts: Vec<&str> = page.text.iter().map(|block| block.text.as_str()).collect();
    assert!(texts.contains(&"uno"), "{texts:?}");
    assert!(texts.contains(&"dos"), "{texts:?}");
    let kept = page.text.iter().find(|block| block.id == 1).unwrap();
    assert_eq!(kept.text, "dos");
    let grouped = page
        .text
        .iter()
        .find(|block| block.id == group.first.unwrap())
        .unwrap();
    assert_eq!(grouped.text, "uno");
}
