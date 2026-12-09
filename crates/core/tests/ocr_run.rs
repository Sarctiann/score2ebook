#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;

use score2ebook_core::ocr;
use score2ebook_core::raster::Raster;

#[test]
fn words_spawn_the_configured_binary_with_its_tessdata_dir() {
    // The test binary has no other tests, so touching the global environment
    // is safe; without this the CI setting would win over `configure`.
    std::env::remove_var("S2E_TESSERACT");
    std::env::remove_var("S2E_TESSDATA");

    let temp = tempfile::tempdir().unwrap();
    let tool_dir = temp.path().join("tool dir");
    std::fs::create_dir_all(tool_dir.join("bin")).unwrap();
    std::fs::create_dir_all(tool_dir.join("tessdata")).unwrap();
    let args_file = temp.path().join("args.txt");

    let script = tool_dir.join("bin").join("tesseract");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\ncat > /dev/null\nprintf '%s\\n' \"$@\" > '{}'\n\
             printf 'level\\tpage_num\\tblock_num\\tpar_num\\tline_num\\tword_num\\tleft\\ttop\\twidth\\theight\\tconf\\ttext\\n'\n\
             printf '5\\t1\\t1\\t1\\t1\\t1\\t0\\t0\\t20\\t20\\t95\\tHola\\n'\n",
            args_file.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    ocr::configure(tool_dir.clone());
    let raster = Raster {
        width: 40,
        height: 40,
        data: vec![255; 40 * 40],
        dpi: 200.0,
        scale: 2.0,
        ink_threshold: 128,
    };
    let words = ocr::words(&raster, "spa").unwrap();
    assert_eq!(words.len(), 1);
    assert_eq!(words[0].text, "Hola");

    let args = std::fs::read_to_string(&args_file).unwrap();
    let lines: Vec<&str> = args.lines().collect();
    assert_eq!(lines[0], "stdin");
    assert_eq!(lines[1], "stdout");
    assert_eq!(lines[2], "--tessdata-dir");
    assert_eq!(lines[3], tool_dir.join("tessdata").to_str().unwrap());
    assert!(lines.contains(&"-l"));
    assert!(lines.contains(&"spa"));
}
