//! Version bumps and the three files that carry the version.

use std::fs;
use std::path::Path;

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

pub fn sync_files(root: &Path, version: &str) -> Result<()> {
    parse_version(version)?;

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
    fs::write(&tauri_path, updated)?;

    Ok(())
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
    let needle = format!("\"{key}\"");
    let line = text.lines().find(|line| line.contains(&needle))?;
    let after = &line[line.find(&needle)? + needle.len()..];
    quoted_value(after)
}

fn replace_json_value(text: &str, key: &str, version: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let mut replaced = false;
    let mut output = String::with_capacity(text.len());
    for line in text.lines() {
        if !replaced && line.contains(&needle) {
            if let Some(colon) = line.find(':') {
                output.push_str(&line[..=colon]);
                output.push_str(&format!(" \"{version}\"\n"));
                replaced = true;
                continue;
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
            "{\n  \"version\": \"0.1.0\"\n}\n",
        )
        .unwrap();

        sync_files(dir.path(), "2.3.4").unwrap();
        let versions = versions_in(dir.path()).unwrap();
        assert_eq!(versions, ("2.3.4".into(), "2.3.4".into(), "2.3.4".into()));
    }
}
