include!("src/version.rs");

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=../../Cargo.toml");
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/refs/tags");
    println!("cargo:rerun-if-changed=../../.git/packed-refs");

    let described = Command::new("git")
        .args([
            "describe",
            "--tags",
            "--always",
            "--dirty",
            "--match",
            "v[0-9]*",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|text| text.trim().to_owned());

    let version = pick(described.as_deref(), env!("CARGO_PKG_VERSION"));
    println!("cargo:rustc-env=S2E_VERSION={version}");
}
