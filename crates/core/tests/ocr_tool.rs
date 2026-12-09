use std::fs;
use std::path::Path;

use score2ebook_core::ocr::{next_to_exe_candidates, resolve};

fn fake_tool_dir(root: &Path) -> std::path::PathBuf {
    let dir = root.join("Program Files").join("tesseract");
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::create_dir_all(dir.join("tessdata")).unwrap();
    fs::write(dir.join("bin").join(exe_name()), b"#!/bin/sh\n").unwrap();
    dir
}

#[cfg(windows)]
fn exe_name() -> &'static str {
    "tesseract.exe"
}

#[cfg(not(windows))]
fn exe_name() -> &'static str {
    "tesseract"
}

#[test]
fn configured_directory_wins_over_path() {
    let temp = tempfile::tempdir().unwrap();
    let dir = fake_tool_dir(temp.path());
    let tool = resolve(Some(&dir), None, None, None).unwrap();
    assert_eq!(tool.binary, dir.join("bin").join(exe_name()));
    assert_eq!(tool.tessdata.as_deref(), Some(dir.join("tessdata").as_path()));
}

#[test]
fn explicit_binary_wins_over_the_configured_directory() {
    let temp = tempfile::tempdir().unwrap();
    let dir = fake_tool_dir(temp.path());
    let binary = temp.path().join("space here").join(exe_name());
    let tool = resolve(Some(&dir), Some(&binary), None, None).unwrap();
    assert_eq!(tool.binary, binary);
    assert_eq!(tool.tessdata, None);
}

#[test]
fn path_is_the_last_resort() {
    let temp = tempfile::tempdir().unwrap();
    let bin_dir = temp.path().join("usr").join("local").join("bin");
    fs::create_dir_all(&bin_dir).unwrap();
    fs::write(bin_dir.join(exe_name()), b"#!/bin/sh\n").unwrap();
    let tool = resolve(None, None, None, Some(bin_dir.as_os_str())).unwrap();
    assert_eq!(tool.binary, bin_dir.join(exe_name()));
    assert_eq!(tool.tessdata, None);
}

#[test]
fn missing_everything_names_the_fix() {
    let error = resolve(None, None, None, None).unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains("S2E_TESSERACT"), "{message}");
    assert!(message.contains("cargo xtask fetch-ocr"), "{message}");
}

#[test]
fn the_cli_looks_next_to_the_executable_and_in_the_macos_resources() {
    let exe_dir = Path::new("/Applications/s2eUI.app/Contents/MacOS");
    let candidates = next_to_exe_candidates(exe_dir);
    assert_eq!(candidates[0], exe_dir.join("tesseract"));
    assert_eq!(
        candidates[1],
        exe_dir.join("..").join("Resources").join("tesseract")
    );
}
