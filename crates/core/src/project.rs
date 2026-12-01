//! The `<name>.score2ebook.json` project file: the pipeline's decisions, saved
//! so a re-export never has to re-detect.

use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::model::Document;

pub const PROJECT_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub doc: Document,
}

impl Project {
    /// Writes pretty JSON through a sibling temp file, so a crash never leaves
    /// a half-written project next to the PDF.
    pub fn save(&self, path: &Path) -> Result<()> {
        let json = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)
            .with_context(|| format!("writing {}", tmp.display()))?;
        std::fs::rename(&tmp, path)
            .with_context(|| format!("moving {} into place", tmp.display()))?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Project> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading {}", path.display()))?;
        let value: serde_json::Value = serde_json::from_str(&text)
            .with_context(|| format!("parsing {}", path.display()))?;

        let version = value
            .get("version")
            .and_then(|v| v.as_u64())
            .unwrap_or_default();
        if version != u64::from(PROJECT_VERSION) {
            bail!(
                "unsupported project version {version}, expected {PROJECT_VERSION}"
            );
        }

        Ok(serde_json::from_value(value)?)
    }
}
