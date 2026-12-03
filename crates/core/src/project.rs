//! The `<name>.score2ebook.json` project file: the pipeline's decisions, saved
//! so a re-export never has to re-detect.

use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::model::{ColorMode, Document};
use crate::pipeline::Options;

pub const PROJECT_VERSION: u32 = 1;

/// Render and detection knobs that survive in the project and are exposed by
/// the review app. PNG compression is deliberately absent: it is an invariant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextStyle {
    pub line_height: f32,
    pub h2_size: f32,
    pub h3_size: f32,
    pub note_size: f32,
    pub footnote_size: f32,
    pub caption_size: f32,
    pub secondary_color: String,
    pub notes_italic: bool,
    pub captions_italic: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            line_height: 1.35,
            h2_size: 1.45,
            h3_size: 1.12,
            note_size: 0.9,
            footnote_size: 0.85,
            caption_size: 0.9,
            secondary_color: "#555555".to_owned(),
            notes_italic: true,
            captions_italic: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub target_width_px: u32,
    pub dpi: f32,
    pub screen_px_height: u32,
    pub color_mode: ColorMode,
    pub text: TextStyle,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            target_width_px: 1400,
            dpi: 300.0,
            screen_px_height: 1872,
            color_mode: ColorMode::Grayscale,
            text: TextStyle::default(),
        }
    }
}

impl Settings {
    pub fn to_options(&self) -> Options {
        Options {
            dpi: self.dpi,
            target_width_px: self.target_width_px,
            screen_px_height: self.screen_px_height,
            color_mode: self.color_mode,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub doc: Document,
    #[serde(default)]
    pub settings: Settings,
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
