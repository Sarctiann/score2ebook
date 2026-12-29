//! Embedded portability skills exposed through the MCP Skills extension.

use anyhow::{bail, Context, Result};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::RpcError;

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

const SKILLS_TTL_MS: u64 = 300_000;

struct EmbeddedSkill {
    name: String,
    description: String,
    frontmatter: Map<String, Value>,
    files: Vec<&'static str>,
}

pub struct SkillCatalog {
    skills: Vec<EmbeddedSkill>,
}

impl SkillCatalog {
    pub fn embedded() -> Result<Self> {
        let mut skills: Vec<EmbeddedSkill> = Vec::new();
        for (relative, _) in SKILL_FILES {
            let directory = relative
                .split('/')
                .next()
                .with_context(|| format!("skill file {relative} has no directory"))?;
            if let Some(skill) = skills.iter().find(|skill| skill.name == directory) {
                if !skill.files.contains(relative) {
                    bail!("duplicate skill file {relative}");
                }
                continue;
            }
            let skill_md_path = format!("{directory}/SKILL.md");
            let (_, skill_md) = SKILL_FILES
                .iter()
                .find(|(path, _)| *path == skill_md_path)
                .with_context(|| format!("skill {directory} has no SKILL.md"))?;
            let frontmatter = parse_frontmatter(skill_md)
                .with_context(|| format!("parsing frontmatter of {skill_md_path}"))?;
            let name = frontmatter
                .get("name")
                .and_then(Value::as_str)
                .with_context(|| format!("{skill_md_path} frontmatter is missing name"))?
                .to_string();
            let description = frontmatter
                .get("description")
                .and_then(Value::as_str)
                .with_context(|| format!("{skill_md_path} frontmatter is missing description"))?
                .to_string();
            if name != directory {
                bail!("skill {directory} frontmatter name is {name}");
            }
            let mut files: Vec<&'static str> = Vec::new();
            for (path, _) in SKILL_FILES {
                if path.starts_with(&format!("{directory}/")) && !files.contains(path) {
                    files.push(path);
                }
            }
            skills.push(EmbeddedSkill {
                name,
                description,
                frontmatter,
                files,
            });
        }
        for (relative, _) in SKILL_FILES {
            if !skills
                .iter()
                .any(|skill| skill.files.iter().any(|file| file == relative))
            {
                bail!("skill file {relative} is not listed in any skill manifest");
            }
        }
        Ok(Self { skills })
    }

    pub fn entries(&self) -> Vec<Value> {
        self.skills.iter().map(skill_entry).collect()
    }

    pub fn get(&self, uri: &str) -> Option<Value> {
        self.skills
            .iter()
            .find(|skill| skill_uri(&skill.name) == uri)
            .map(skill_entry)
    }

    pub fn resources(&self) -> Vec<Value> {
        let mut resources = Vec::new();
        for skill in &self.skills {
            for file in &skill.files {
                let uri = resource_uri(file);
                let relative = file
                    .split_once('/')
                    .map_or(*file, |(_, rest)| rest);
                let mut entry = json!({
                    "uri": uri,
                    "name": relative,
                    "mimeType": mime_type(file),
                });
                if *file == format!("{}/SKILL.md", skill.name) {
                    entry["description"] = Value::String(skill.description.clone());
                }
                resources.push(entry);
            }
        }
        resources
    }

    pub fn read(&self, uri: &str) -> Option<&'static [u8]> {
        SKILL_FILES
            .iter()
            .find(|(file, _)| resource_uri(file) == uri)
            .map(|(_, content)| content.as_bytes())
    }

    fn mime_for(&self, uri: &str) -> Option<&'static str> {
        SKILL_FILES
            .iter()
            .find(|(file, _)| resource_uri(file) == uri)
            .map(|(file, _)| mime_type(file))
    }
}

fn skill_uri(name: &str) -> String {
    format!("skill://{name}/SKILL.md")
}

fn resource_uri(file: &str) -> String {
    let (directory, relative) = file.split_once('/').unwrap_or((file, ""));
    format!("skill://{directory}/{relative}")
}

fn mime_type(file: &str) -> &'static str {
    match file.rsplit('.').next() {
        Some("md") => "text/markdown",
        Some("json") => "application/json",
        _ => "text/plain",
    }
}

fn skill_entry(skill: &EmbeddedSkill) -> Value {
    let resources: Vec<Value> = skill
        .files
        .iter()
        .map(|file| {
            let (_, content) = SKILL_FILES
                .iter()
                .find(|(path, _)| path == file)
                .expect("embedded skill file exists");
            let digest = Sha256::digest(content.as_bytes());
            let hex: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
            json!({
                "uri": resource_uri(file),
                "digest": format!("sha256:{hex}"),
                "size": content.len(),
            })
        })
        .collect();
    json!({
        "uri": skill_uri(&skill.name),
        "frontmatter": Value::Object(skill.frontmatter.clone()),
        "resources": resources,
    })
}

fn parse_frontmatter(content: &str) -> Result<Map<String, Value>> {
    let mut lines = content.lines();
    if lines.next().map(str::trim) != Some("---") {
        bail!("missing opening frontmatter delimiter");
    }
    let mut frontmatter = Map::new();
    let mut closed = false;
    for line in lines {
        if line.trim() == "---" {
            closed = true;
            break;
        }
        let Some((key, raw)) = line.split_once(':') else {
            bail!("invalid frontmatter line: {line}");
        };
        let key = key.trim();
        if key.is_empty() {
            bail!("empty frontmatter key");
        }
        let value = raw.trim();
        let value = if (value.starts_with('"') && value.ends_with('"'))
            || (value.starts_with('\'') && value.ends_with('\''))
        {
            &value[1..value.len() - 1]
        } else {
            value
        };
        frontmatter.insert(key.to_string(), Value::String(value.to_string()));
    }
    if !closed {
        bail!("missing closing frontmatter delimiter");
    }
    Ok(frontmatter)
}

pub fn list_response(catalog: &SkillCatalog) -> Value {
    let mut result = cacheable(json!({ "skills": catalog.entries() }));
    result["resultType"] = json!("complete");
    result
}

pub fn get_response(catalog: &SkillCatalog, uri: &str) -> Result<Value, RpcError> {
    let Some(skill) = catalog.get(uri) else {
        return Err(RpcError::invalid_params(format!("unknown skill URI: {uri}")));
    };
    let mut result = cacheable(json!({ "skill": skill }));
    result["resultType"] = json!("complete");
    Ok(result)
}

pub fn resources_list_response(catalog: &SkillCatalog) -> Value {
    let mut result = cacheable(json!({ "resources": catalog.resources() }));
    result["resultType"] = json!("complete");
    result
}

pub fn resources_read_response(catalog: &SkillCatalog, uri: &str) -> Result<Value, RpcError> {
    let Some(bytes) = catalog.read(uri) else {
        return Err(RpcError::invalid_params(format!("unknown resource URI: {uri}")));
    };
    let Some(mime) = catalog.mime_for(uri) else {
        return Err(RpcError::invalid_params(format!("unknown resource URI: {uri}")));
    };
    let text = std::str::from_utf8(bytes)
        .map_err(|_| RpcError::internal(format!("resource {uri} is not UTF-8")))?;
    let mut result = cacheable(json!({
        "contents": [{ "uri": uri, "mimeType": mime, "text": text }]
    }));
    result["resultType"] = json!("complete");
    Ok(result)
}

fn cacheable(mut result: Value) -> Value {
    result["ttlMs"] = json!(SKILLS_TTL_MS);
    result["cacheScope"] = json!("public");
    result
}
