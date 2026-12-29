use std::path::Path;
use std::process::{Command, Output};

fn s2e() -> Command {
    Command::new(env!("CARGO_BIN_EXE_s2e"))
}

fn run(args: &[&str]) -> Output {
    s2e().args(args).output().unwrap()
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap()
}

#[test]
fn help_lists_the_skill_installer() {
    let output = run(&["--help"]);
    assert_success(&output);
    let help = String::from_utf8_lossy(&output.stdout);
    assert!(help.contains("--get-skills"), "{help}");
}

#[test]
fn no_arguments_still_show_help() {
    let output = run(&[]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Usage:"), "{stderr}");
    assert!(stderr.contains("--get-skills"), "{stderr}");
}

#[test]
fn an_explicit_target_receives_the_embedded_skill() {
    let work = tempfile::tempdir().unwrap();
    let target = work.path().join("skills with spaces");
    let output = s2e()
        .current_dir(work.path())
        .args(["--get-skills", target.to_str().unwrap()])
        .output()
        .unwrap();
    assert_success(&output);

    let skill = read(&target.join("score2ebook/SKILL.md"));
    assert!(skill.contains("name: score2ebook"), "{skill}");
    for (directory, name) in [
        ("score2ebook-quality-review", "score2ebook-quality-review"),
        ("score2ebook-text-review", "score2ebook-text-review"),
        ("score2ebook-visual-review", "score2ebook-visual-review"),
        ("score2ebook-collab", "score2ebook-collab"),
        ("score2ebook-slices", "score2ebook-slices"),
        ("score2ebook-merge", "score2ebook-merge"),
        ("score2ebook-translate", "score2ebook-translate"),
        ("score2ebook-book", "score2ebook-book"),
    ] {
        let skill = read(&target.join(directory).join("SKILL.md"));
        assert!(skill.contains(&format!("name: {name}")), "{skill}");
    }
    let schema: serde_json::Value = serde_json::from_slice(
        &std::fs::read(target.join("score2ebook-quality-review/assets/quality-review.schema.json"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(schema["type"], "object");
    for relative in [
        "score2ebook/references/api.md",
        "score2ebook-quality-review/SKILL.md",
        "score2ebook-quality-review/references/tracking.md",
        "score2ebook-quality-review/assets/quality-review.schema.json",
        "score2ebook-quality-review/assets/quality-review.md",
        "score2ebook-text-review/SKILL.md",
        "score2ebook-text-review/references/text-checks.md",
        "score2ebook-text-review/scripts/epub_pages.py",
        "score2ebook-visual-review/SKILL.md",
        "score2ebook-visual-review/references/visual-checks.md",
        "score2ebook-collab/SKILL.md",
        "score2ebook-slices/SKILL.md",
        "score2ebook-slices/references/series.md",
        "score2ebook-merge/SKILL.md",
        "score2ebook-merge/references/merge-checks.md",
        "score2ebook-translate/SKILL.md",
        "score2ebook-translate/references/translation-workflow.md",
        "score2ebook-book/SKILL.md",
        "score2ebook-book/references/book-model.md",
    ] {
        assert!(target.join(relative).is_file(), "missing {relative}");
    }
    let collab = read(&target.join("score2ebook-collab/SKILL.md"));
    assert!(collab.contains("s2e open"));
    assert!(collab.contains("s2e open --list"));
    assert!(collab.contains("s2e open --port"));
    assert!(collab.contains("/api/presence"));
    assert!(collab.contains("presence.user"));
    assert!(collab.contains("/api/detect"));
    assert!(collab.contains("abre la sesión"));
    assert!(collab.contains("open the session"));
    let slices = read(&target.join("score2ebook-slices/SKILL.md"));
    for keyword in [
        "s2e split",
        "--previous",
        "to page",
        "trailing_section",
        "overlap_next",
        "--count",
        "series",
    ] {
        assert!(slices.contains(keyword), "slices skill missing {keyword}:\n{slices}");
    }
    assert!(
        slices.contains("never") || slices.contains("do not"),
        "slices skill missing guardrail:\n{slices}"
    );
    assert!(
        slices.contains("slicing") || slices.contains("tomos"),
        "slices skill missing trigger word:\n{slices}"
    );
    let slices_ref = read(&target.join("score2ebook-slices/references/series.md"));
    for keyword in [
        "trailing_section",
        "overlap_next",
        "--previous",
        "s2e split",
        "POST /api/split",
        "split_project",
        "series",
    ] {
        assert!(
            slices_ref.contains(keyword),
            "series reference missing {keyword}:\n{slices_ref}"
        );
    }

    let merge = read(&target.join("score2ebook-merge/SKILL.md"));
    for keyword in [
        "s2e merge",
        "--force",
        "--on-conflict",
        "source PDF",
        "series",
        "tomos",
    ] {
        assert!(merge.contains(keyword), "merge skill missing {keyword}:\n{merge}");
    }
    assert!(
        merge.contains("never") || merge.contains("do not"),
        "merge skill missing guardrail:\n{merge}"
    );
    let merge_ref = read(&target.join("score2ebook-merge/references/merge-checks.md"));
    for keyword in ["sha256", "overlap", "--on-conflict", "--force", "series"] {
        assert!(
            merge_ref.contains(keyword),
            "merge reference missing {keyword}:\n{merge_ref}"
        );
    }

    let translate = read(&target.join("score2ebook-translate/SKILL.md"));
    for keyword in [
        "<<traducción>>",
        "absorbed",
        "update_text",
        "/api/page",
        "PUT /api/translation",
        "images",
        "crop",
        "section",
        "slice",
    ] {
        assert!(
            translate.contains(keyword),
            "translate skill missing {keyword}:\n{translate}"
        );
    }
    assert!(
        translate.contains("never") || translate.contains("do not"),
        "translate skill missing guardrail:\n{translate}"
    );
    let translate_ref =
        read(&target.join("score2ebook-translate/references/translation-workflow.md"));
    for keyword in [
        "<<traducción>>",
        "absorbed",
        "PUT /api/page",
        "update_translation",
        "update_page_translation",
        "add_translation",
    ] {
        assert!(
            translate_ref.contains(keyword),
            "translation reference missing {keyword}:\n{translate_ref}"
        );
    }

    let book = read(&target.join("score2ebook-book/SKILL.md"));
    for keyword in [
        "--mode",
        "auto",
        "book",
        "figure",
        "formula",
        "Heading",
        "Code",
        "text_repair",
        "<<traducción>>",
        "detection_mode",
    ] {
        assert!(
            book.contains(keyword),
            "book skill missing {keyword}:\n{book}"
        );
    }
    assert!(
        book.contains("never") || book.contains("do not"),
        "book skill missing guardrail:\n{book}"
    );
    assert!(
        book.contains("real textbook"),
        "book skill missing source-text guardrail:\n{book}"
    );
    let book_model = read(&target.join("score2ebook-book/references/book-model.md"));
    for keyword in [
        "DetectionMode",
        "BlockKind::Code",
        "RegionKind::Formula",
        "MathInfo",
        "PageTextRepair",
        "PROJECT_VERSION",
    ] {
        assert!(
            book_model.contains(keyword),
            "book model reference missing {keyword}:\n{book_model}"
        );
    }
    let docs =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/mcp.md"))
            .unwrap();
    for keyword in [
        "score2ebook-book",
        "detection_mode",
        "Text",
        "legible",
        "Figures",
    ] {
        assert!(docs.contains(keyword), "docs/mcp.md missing {keyword}");
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("installed"), "{stdout}");
}

#[test]
fn installing_twice_is_idempotent() {
    let target = tempfile::tempdir().unwrap();
    let first = run(&["--get-skills", target.path().to_str().unwrap()]);
    assert_success(&first);
    let second = run(&["--get-skills", target.path().to_str().unwrap()]);
    assert_success(&second);
    let stdout = String::from_utf8_lossy(&second.stdout);
    assert!(stdout.contains("unchanged"), "{stdout}");
}

#[test]
fn an_existing_different_skill_is_preserved_without_force() {
    let target = tempfile::tempdir().unwrap();
    let skill = target.path().join("score2ebook/SKILL.md");
    std::fs::create_dir_all(skill.parent().unwrap()).unwrap();
    std::fs::write(&skill, "custom skill\n").unwrap();

    let output = run(&["--get-skills", target.path().to_str().unwrap()]);
    assert!(!output.status.success());
    assert_eq!(read(&skill), "custom skill\n");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("kept existing"), "{stdout}");
}

#[test]
fn force_replaces_an_existing_different_skill() {
    let target = tempfile::tempdir().unwrap();
    let skill = target.path().join("score2ebook/SKILL.md");
    std::fs::create_dir_all(skill.parent().unwrap()).unwrap();
    std::fs::write(&skill, "custom skill\n").unwrap();

    let output = run(&["--get-skills", target.path().to_str().unwrap(), "--force"]);
    assert_success(&output);
    assert!(read(&skill).contains("name: score2ebook"));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("updated"), "{stdout}");
}

#[test]
fn a_project_root_is_auto_detected() {
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir(project.path().join(".git")).unwrap();
    let nested = project.path().join("nested/directory");
    std::fs::create_dir_all(&nested).unwrap();

    let output = s2e()
        .current_dir(&nested)
        .arg("--get-skills")
        .output()
        .unwrap();
    assert_success(&output);
    assert!(project
        .path()
        .join(".agents/skills/score2ebook/SKILL.md")
        .is_file());
}

#[test]
fn the_opencode_global_directory_is_auto_detected() {
    let home = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let output = s2e()
        .current_dir(work.path())
        .env("HOME", home.path())
        .env_remove("XDG_CONFIG_HOME")
        .arg("--get-skills")
        .output()
        .unwrap();
    assert_success(&output);
    assert!(home
        .path()
        .join(".config/opencode/skills/score2ebook/SKILL.md")
        .is_file());
}

#[test]
fn xdg_config_home_is_preferred_for_the_global_target() {
    let home = tempfile::tempdir().unwrap();
    let xdg = tempfile::tempdir().unwrap();
    let work = tempfile::tempdir().unwrap();
    let output = s2e()
        .current_dir(work.path())
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", xdg.path())
        .arg("--get-skills")
        .output()
        .unwrap();
    assert_success(&output);
    assert!(xdg
        .path()
        .join("opencode/skills/score2ebook/SKILL.md")
        .is_file());
    assert!(!home
        .path()
        .join(".config/opencode/skills/score2ebook/SKILL.md")
        .exists());
}

#[test]
fn force_requires_the_skill_installer() {
    let output = run(&["--force"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--get-skills"));
}

#[test]
fn the_skill_installer_cannot_be_combined_with_a_subcommand() {
    let output = run(&["convert", "book.pdf", "--get-skills"]);
    assert!(!output.status.success());
}

#[test]
fn a_bare_subcommand_name_is_not_treated_as_a_target() {
    let work = tempfile::tempdir().unwrap();
    let output = s2e()
        .current_dir(work.path())
        .args(["--get-skills", "convert"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!work.path().join("convert").exists());
    assert!(String::from_utf8_lossy(&output.stderr).contains("cannot be combined"));
}
