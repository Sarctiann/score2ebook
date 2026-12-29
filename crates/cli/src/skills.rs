//! Installs the portable skill bundle embedded in the CLI.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

const SKILL_FILES: &[(&str, &str)] = &[
    (
        "score2ebook/SKILL.md",
        include_str!("../../../.agents/skills/score2ebook/SKILL.md"),
    ),
    (
        "score2ebook/references/api.md",
        include_str!("../../../.agents/skills/score2ebook/references/api.md"),
    ),
    (
        "score2ebook-quality-review/SKILL.md",
        include_str!("../../../.agents/skills/score2ebook-quality-review/SKILL.md"),
    ),
    (
        "score2ebook-quality-review/references/tracking.md",
        include_str!("../../../.agents/skills/score2ebook-quality-review/references/tracking.md"),
    ),
    (
        "score2ebook-quality-review/assets/quality-review.schema.json",
        include_str!(
            "../../../.agents/skills/score2ebook-quality-review/assets/quality-review.schema.json"
        ),
    ),
    (
        "score2ebook-quality-review/assets/quality-review.md",
        include_str!("../../../.agents/skills/score2ebook-quality-review/assets/quality-review.md"),
    ),
    (
        "score2ebook-text-review/SKILL.md",
        include_str!("../../../.agents/skills/score2ebook-text-review/SKILL.md"),
    ),
    (
        "score2ebook-text-review/references/text-checks.md",
        include_str!("../../../.agents/skills/score2ebook-text-review/references/text-checks.md"),
    ),
    (
        "score2ebook-text-review/scripts/epub_pages.py",
        include_str!("../../../.agents/skills/score2ebook-text-review/scripts/epub_pages.py"),
    ),
    (
        "score2ebook-visual-review/SKILL.md",
        include_str!("../../../.agents/skills/score2ebook-visual-review/SKILL.md"),
    ),
    (
        "score2ebook-collab/SKILL.md",
        include_str!("../../../.agents/skills/score2ebook-collab/SKILL.md"),
    ),
    (
        "score2ebook-visual-review/references/visual-checks.md",
        include_str!(
            "../../../.agents/skills/score2ebook-visual-review/references/visual-checks.md"
        ),
    ),
    (
        "score2ebook-slices/SKILL.md",
        include_str!("../../../.agents/skills/score2ebook-slices/SKILL.md"),
    ),
    (
        "score2ebook-slices/references/series.md",
        include_str!("../../../.agents/skills/score2ebook-slices/references/series.md"),
    ),
    (
        "score2ebook-merge/SKILL.md",
        include_str!("../../../.agents/skills/score2ebook-merge/SKILL.md"),
    ),
    (
        "score2ebook-merge/references/merge-checks.md",
        include_str!("../../../.agents/skills/score2ebook-merge/references/merge-checks.md"),
    ),
    (
        "score2ebook-translate/SKILL.md",
        include_str!("../../../.agents/skills/score2ebook-translate/SKILL.md"),
    ),
    (
        "score2ebook-translate/references/translation-workflow.md",
        include_str!(
            "../../../.agents/skills/score2ebook-translate/references/translation-workflow.md"
        ),
    ),
    (
        "score2ebook-book/SKILL.md",
        include_str!("../../../.agents/skills/score2ebook-book/SKILL.md"),
    ),
    (
        "score2ebook-book/references/book-model.md",
        include_str!("../../../.agents/skills/score2ebook-book/references/book-model.md"),
    ),
];

pub fn install(target: Option<&Path>, force: bool) -> Result<()> {
    let target = target.map_or_else(detect_target, |path| Ok(path.to_path_buf()))?;
    fs::create_dir_all(&target).with_context(|| format!("creating {}", target.display()))?;

    let mut conflicts = 0usize;
    for (relative, content) in SKILL_FILES {
        let path = target.join(relative);
        if path.exists() {
            let existing =
                fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            if existing == *content {
                println!("unchanged {relative}");
                continue;
            }
            if !force {
                println!("kept existing {relative}");
                conflicts += 1;
                continue;
            }
            fs::write(&path, content).with_context(|| format!("writing {}", path.display()))?;
            println!("updated {relative}");
        } else {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .with_context(|| format!("creating {}", parent.display()))?;
            }
            fs::write(&path, content).with_context(|| format!("writing {}", path.display()))?;
            println!("installed {relative}");
        }
    }

    println!("target {}", target.display());
    if conflicts > 0 {
        bail!("kept {conflicts} existing skill file(s); re-run with --force to replace them");
    }
    Ok(())
}

fn detect_target() -> Result<PathBuf> {
    let current = std::env::current_dir().context("reading the current directory")?;
    for ancestor in current.ancestors() {
        if ancestor.join(".git").exists() || ancestor.join(".agents").exists() {
            return Ok(ancestor.join(".agents/skills"));
        }
    }
    global_target()
}

fn global_target() -> Result<PathBuf> {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from) {
        if xdg.is_absolute() {
            return Ok(xdg.join("opencode/skills"));
        }
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or_else(|| anyhow::anyhow!("cannot resolve the home directory; pass a target path"))?;
    Ok(home.join(".config/opencode/skills"))
}
