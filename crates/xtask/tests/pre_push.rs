#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn git(dir: &Path, args: &[&str]) {
    assert!(Command::new("git")
        .args(args)
        .current_dir(dir)
        .status()
        .unwrap()
        .success());
}

fn repo() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["config", "user.email", "t@example.com"]);
    git(&root, &["config", "user.name", "T"]);
    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace.package]\nversion = \"1.2.3\"\n",
    )
    .unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-qm", "init"]);
    let hook = root.join("pre-push");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/githooks/pre-push"),
        &hook,
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    (dir, hook)
}

fn head(dir: &Path) -> String {
    String::from_utf8(
        Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(dir)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_owned()
}

fn run(hook: &Path, cwd: &Path, stdin: &str, skip: bool) -> std::process::Output {
    let mut command = Command::new(hook);
    command
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if skip {
        command.env("S2E_SKIP_VERSION", "1");
    } else {
        command.env_remove("S2E_SKIP_VERSION");
    }
    let mut child = command.spawn().unwrap();
    use std::io::Write;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn an_untagged_push_to_main_is_refused() {
    let (dir, hook) = repo();
    let line = format!("refs/heads/main {} refs/heads/main 0000\n", head(dir.path()));
    let output = run(&hook, dir.path(), &line, false);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("cargo run -p xtask -- release"), "{stderr}");
}

#[test]
fn a_tagged_push_with_its_tag_passes() {
    let (dir, hook) = repo();
    git(dir.path(), &["tag", "-a", "v1.2.3", "-m", "release"]);
    let sha = head(dir.path());
    let line = format!(
        "refs/heads/main {sha} refs/heads/main 0000\nrefs/tags/v1.2.3 {sha} refs/tags/v1.2.3 0000\n"
    );
    let output = run(&hook, dir.path(), &line, false);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn the_tag_must_travel_in_the_same_push() {
    let (dir, hook) = repo();
    git(dir.path(), &["tag", "-a", "v1.2.3", "-m", "release"]);
    let line = format!("refs/heads/main {} refs/heads/main 0000\n", head(dir.path()));
    let output = run(&hook, dir.path(), &line, false);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("not part of this push"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn a_feature_branch_and_the_skip_variable_are_allowed() {
    let (dir, hook) = repo();
    let sha = head(dir.path());
    let feature = format!("refs/heads/feature {sha} refs/heads/feature 0000\n");
    assert!(run(&hook, dir.path(), &feature, false).status.success());
    let main = format!("refs/heads/main {sha} refs/heads/main 0000\n");
    assert!(run(&hook, dir.path(), &main, true).status.success());
}
