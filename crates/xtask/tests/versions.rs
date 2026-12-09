use std::path::Path;

#[test]
fn the_three_version_files_agree() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (workspace, app, tauri) = xtask::release::versions_in(&root).unwrap();
    assert_eq!(workspace, app, "src-tauri/Cargo.toml disagrees");
    assert_eq!(workspace, tauri, "tauri.conf.json disagrees");
}
