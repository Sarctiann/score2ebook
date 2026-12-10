//! Version bumps and the three files that carry the version.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{bail, Context, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bump {
    Patch,
    Minor,
    Major,
}

pub fn parse_version(text: &str) -> Result<(u64, u64, u64)> {
    let parts: Vec<&str> = text.split('.').collect();
    if parts.len() != 3 {
        bail!("'{text}' is not a X.Y.Z version");
    }
    let mut numbers = [0u64; 3];
    for (slot, part) in numbers.iter_mut().zip(&parts) {
        *slot = part
            .parse()
            .with_context(|| format!("'{text}' is not a X.Y.Z version"))?;
    }
    Ok((numbers[0], numbers[1], numbers[2]))
}

pub fn next_version(current: &str, bump: Bump) -> Result<String> {
    let (major, minor, patch) = parse_version(current)?;
    let (major, minor, patch) = match bump {
        Bump::Patch => (major, minor, patch + 1),
        Bump::Minor => (major, minor + 1, 0),
        Bump::Major => (major + 1, 0, 0),
    };
    Ok(format!("{major}.{minor}.{patch}"))
}

/// Workspace, app and Tauri config versions, in that order.
pub fn versions_in(root: &Path) -> Result<(String, String, String)> {
    let workspace = fs::read_to_string(root.join("Cargo.toml"))
        .context("reading the workspace Cargo.toml")?;
    let workspace = section_value(&workspace, "[workspace.package]", "version")
        .context("no [workspace.package] version")?;

    let app = fs::read_to_string(root.join("src-tauri").join("Cargo.toml"))
        .context("reading src-tauri/Cargo.toml")?;
    let app = section_value(&app, "[package]", "version")
        .context("no [package] version in src-tauri/Cargo.toml")?;

    let tauri = fs::read_to_string(root.join("src-tauri").join("tauri.conf.json"))
        .context("reading tauri.conf.json")?;
    let tauri = json_value(&tauri, "version").context("no version in tauri.conf.json")?;

    Ok((workspace, app, tauri))
}

pub fn sync_files(root: &Path, version: &str) -> Result<()> {    parse_version(version)?;

    let workspace_path = root.join("Cargo.toml");
    let workspace = fs::read_to_string(&workspace_path)?;
    let updated = replace_section_value(&workspace, "[workspace.package]", "version", version)
        .context("no [workspace.package] version")?;
    fs::write(&workspace_path, updated)?;

    let app_path = root.join("src-tauri").join("Cargo.toml");
    let app = fs::read_to_string(&app_path)?;
    let updated = replace_section_value(&app, "[package]", "version", version)
        .context("no [package] version in src-tauri/Cargo.toml")?;
    fs::write(&app_path, updated)?;

    let tauri_path = root.join("src-tauri").join("tauri.conf.json");
    let tauri = fs::read_to_string(&tauri_path)?;
    let updated = replace_json_value(&tauri, "version", version)
        .context("no version in tauri.conf.json")?;
    let _: serde_json::Value =
        serde_json::from_str(&updated).context("syncing broke tauri.conf.json")?;
    fs::write(&tauri_path, updated)?;

    Ok(())
}

/// The release planned for `root`; nothing is written until `run` is called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub version: String,
}

pub fn plan_release(
    root: &Path,
    explicit: Option<&str>,
    bump: Bump,
    dry_run: bool,
) -> Result<Plan> {
    let status = git(root, &["status", "--porcelain"])?;
    if !status.trim().is_empty() {
        bail!("the working tree is dirty; commit or stash first");
    }
    let branch = git(root, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    if branch.trim() != "main" {
        bail!("release from main, not {}", branch.trim());
    }
    let tag_on_head = git(root, &["tag", "--points-at", "HEAD"])?;
    if !tag_on_head.trim().is_empty() {
        bail!("HEAD is already tagged {}", tag_on_head.trim());
    }
    if git_ok(root, &["rev-parse", "--verify", "origin/main"]).is_some()
        && git_ok(root, &["merge-base", "--is-ancestor", "origin/main", "HEAD"]).is_none()
    {
        bail!("origin/main has commits this branch does not; pull first");
    }

    let base = last_tag_version(root)?.unwrap_or(versions_in(root)?.0);
    let version = match explicit {
        Some(value) => {
            parse_version(value)?;
            value.to_owned()
        }
        None => next_version(&base, bump)?,
    };
    if git_ok(root, &["rev-parse", "--verify", &format!("refs/tags/v{version}")]).is_some() {
        bail!("tag v{version} already exists");
    }

    if dry_run {
        println!("would release v{version} (base {base})");
        println!("  Cargo.toml, src-tauri/Cargo.toml, src-tauri/tauri.conf.json");
        println!("  git commit -m \"chore(release): v{version}\"");
        println!("  git tag -a v{version}");
        println!("  git push --follow-tags origin main");
    }

    Ok(Plan { version })
}

pub fn run(
    root: &Path,
    explicit: Option<&str>,
    bump: Bump,
    dry_run: bool,
    no_hook: bool,
) -> Result<()> {
    let plan = plan_release(root, explicit, bump, dry_run)?;
    if dry_run {
        return Ok(());
    }
    if !no_hook && !hooks_installed(root) {
        bail!(
            "the pre-push guard is not installed; run \
             `git config core.hooksPath scripts/githooks` or pass --no-hook"
        );
    }

    sync_files(root, &plan.version)?;

    let check = std::process::Command::new("cargo")
        .args(["check", "--quiet"])
        .current_dir(root)
        .status()
        .context("running cargo check to refresh Cargo.lock")?;
    if !check.success() {
        bail!("cargo check failed after the bump");
    }

    // `src-tauri` is its own workspace, so its lockfile is separate. Resolve
    // it too or the first app build leaves a version diff behind.
    let app_metadata = Command::new("cargo")
        .args([
            "metadata",
            "--quiet",
            "--format-version",
            "1",
            "--manifest-path",
            "src-tauri/Cargo.toml",
        ])
        .stdout(Stdio::null())
        .current_dir(root)
        .status()
        .context("refreshing src-tauri/Cargo.lock")?;
    if !app_metadata.success() {
        bail!("cargo metadata failed for src-tauri after the bump");
    }

    for file in [
        "Cargo.toml",
        "Cargo.lock",
        "src-tauri/Cargo.toml",
        "src-tauri/Cargo.lock",
        "src-tauri/tauri.conf.json",
    ] {
        git(root, &["add", file])?;
    }
    let staged = git(root, &["diff", "--cached", "--name-only"])?;
    if staged.trim().is_empty() {
        println!("v{} was already on disk; tagging HEAD", plan.version);
    } else {
        git(
            root,
            &["commit", "-m", &format!("chore(release): v{}", plan.version)],
        )?;
    }

    let tag = format!("v{}", plan.version);
    git(
        root,
        &["tag", "-a", &tag, "-m", &format!("score2ebook {tag}")],
    )?;
    git(root, &["push", "--follow-tags", "origin", "main"])?;
    println!("released {tag}");
    Ok(())
}

fn hooks_installed(root: &Path) -> bool {
    git_ok(root, &["config", "--get", "core.hooksPath"])
        .is_some_and(|path| path.trim() == "scripts/githooks")
}

fn last_tag_version(root: &Path) -> Result<Option<String>> {
    let Some(text) = git_ok(
        root,
        &[
            "describe",
            "--tags",
            "--abbrev=0",
            "--match",
            "v[0-9]*",
        ],
    ) else {
        return Ok(None);
    };
    let tag = text.trim();
    let version = tag.strip_prefix('v').unwrap_or(tag);
    parse_version(version)?;
    Ok(Some(version.to_owned()))
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .context("running git")?;
    if !output.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn git_ok(root: &Path, args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .ok()?;
    output.status.success().then(|| {
        String::from_utf8_lossy(&output.stdout).into_owned()
    })
}

fn section_value(text: &str, header: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            inside = trimmed == header;
            continue;
        }
        if inside && is_key_line(trimmed, key) {
            return quoted_value(trimmed);
        }
    }
    None
}

fn replace_section_value(text: &str, header: &str, key: &str, version: &str) -> Option<String> {
    let mut inside = false;
    let mut output = String::with_capacity(text.len());
    let mut replaced = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            inside = trimmed == header;
        } else if inside && !replaced && is_key_line(trimmed, key) {
            output.push_str(&format!("{key} = \"{version}\"\n"));
            replaced = true;
            continue;
        }
        output.push_str(line);
        output.push('\n');
    }
    replaced.then_some(output)
}

fn is_key_line(line: &str, key: &str) -> bool {
    line.strip_prefix(key)
        .is_some_and(|rest| rest.trim_start().starts_with('='))
}

fn json_value(text: &str, key: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    value.get(key)?.as_str().map(ToOwned::to_owned)
}

fn replace_json_value(text: &str, key: &str, version: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let mut replaced = false;
    let mut output = String::with_capacity(text.len());
    for line in text.lines() {
        if !replaced {
            if let Some(key_at) = line.find(&needle) {
                let after_key = key_at + needle.len();
                if let Some(colon) = line[after_key..].find(':') {
                    let after_colon = after_key + colon + 1;
                    if let Some(open) = line[after_colon..].find('"').map(|at| after_colon + at) {
                        if let Some(close) = line[open + 1..].find('"').map(|at| open + 1 + at) {
                            output.push_str(&line[..=open]);
                            output.push_str(version);
                            output.push_str(&line[close..]);
                            output.push('\n');
                            replaced = true;
                            continue;
                        }
                    }
                }
            }
        }
        output.push_str(line);
        output.push('\n');
    }
    replaced.then_some(output)
}

fn quoted_value(text: &str) -> Option<String> {
    let start = text.find('"')? + 1;
    let end = text[start..].find('"')? + start;
    Some(text[start..end].to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bumps_each_part_and_resets_the_rest() {
        assert_eq!(next_version("0.1.0", Bump::Patch).unwrap(), "0.1.1");
        assert_eq!(next_version("0.1.3", Bump::Minor).unwrap(), "0.2.0");
        assert_eq!(next_version("1.4.2", Bump::Major).unwrap(), "2.0.0");
    }

    #[test]
    fn rejects_a_malformed_version() {
        assert!(next_version("0.1", Bump::Patch).is_err());
        assert!(next_version("1.0.0-beta", Bump::Patch).is_err());
    }

    #[test]
    fn syncing_rewrites_the_three_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src-tauri")).unwrap();
        std::fs::write(
            dir.path().join("Cargo.toml"),
            "[workspace.package]\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("src-tauri").join("Cargo.toml"),
            "[package]\nname = \"s2e-app\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("src-tauri").join("tauri.conf.json"),
            "{\n  \"version\": \"0.1.0\",\n  \"next\": true\n}\n",
        )
        .unwrap();

        sync_files(dir.path(), "2.3.4").unwrap();
        let versions = versions_in(dir.path()).unwrap();
        assert_eq!(versions, ("2.3.4".into(), "2.3.4".into(), "2.3.4".into()));
        let json = std::fs::read_to_string(dir.path().join("src-tauri").join("tauri.conf.json"))
            .unwrap();
        assert_eq!(
            json, "{\n  \"version\": \"2.3.4\",\n  \"next\": true\n}\n",
            "the version line must be replaced, not duplicated"
        );
        assert!(
            json.contains("\"version\": \"2.3.4\","),
            "the comma must survive: {json}"
        );
        serde_json::from_str::<serde_json::Value>(&json).expect("valid JSON");
    }

    #[test]
    fn a_dry_run_reports_the_next_version_without_writing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("src-tauri")).unwrap();
        std::fs::write(
            root.join("Cargo.toml"),
            "[workspace.package]\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("src-tauri").join("Cargo.toml"),
            "[package]\nname = \"s2e-app\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("src-tauri").join("tauri.conf.json"),
            "{\n  \"version\": \"0.1.0\"\n}\n",
        )
        .unwrap();

        let git = |args: &[&str]| {
            assert!(std::process::Command::new("git")
                .args(args)
                .current_dir(root)
                .status()
                .unwrap()
                .success());
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.email", "t@example.com"]);
        git(&["config", "user.name", "T"]);
        git(&["add", "."]);
        git(&["commit", "-qm", "init"]);

        let before = versions_in(root).unwrap();
        let plan = plan_release(root, Some("9.9.9"), Bump::Patch, true).unwrap();
        assert_eq!(plan.version, "9.9.9");
        assert_eq!(versions_in(root).unwrap(), before);
    }
}
