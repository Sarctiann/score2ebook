fn main() {
    let attributes =
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
            "pick_bundle",
            "pick_output",
            "pick_source",
            "set_dirty",
            "arm_close_guard",
            "close_now",
        ]));
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
