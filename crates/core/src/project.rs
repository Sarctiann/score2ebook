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
pub struct TextStyleEntry {
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    /// Adds a rule under the element.
    pub divider: bool,
    pub color: String,
}

impl Default for TextStyleEntry {
    fn default() -> Self {
        Self {
            size: 1.0,
            bold: false,
            italic: false,
            divider: false,
            color: "#333333".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DividerStyle {
    /// Percentage of the text column.
    pub width: f32,
    /// Thickness in pixels.
    pub weight: f32,
    pub color: String,
}

impl Default for DividerStyle {
    fn default() -> Self {
        Self {
            width: 100.0,
            weight: 1.0,
            color: "#bbbbbb".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextStyle {
    pub line_height: f32,
    pub h2: TextStyleEntry,
    pub h3: TextStyleEntry,
    pub note: TextStyleEntry,
    pub footnote: TextStyleEntry,
    pub caption: TextStyleEntry,
    pub divider: DividerStyle,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            line_height: 1.35,
            h2: TextStyleEntry {
                size: 1.45,
                bold: true,
                color: "#222222".to_owned(),
                ..TextStyleEntry::default()
            },
            h3: TextStyleEntry {
                size: 1.12,
                bold: true,
                color: "#444444".to_owned(),
                ..TextStyleEntry::default()
            },
            note: TextStyleEntry {
                size: 0.9,
                italic: true,
                color: "#555555".to_owned(),
                ..TextStyleEntry::default()
            },
            footnote: TextStyleEntry {
                size: 0.85,
                color: "#666666".to_owned(),
                ..TextStyleEntry::default()
            },
            caption: TextStyleEntry {
                size: 0.9,
                italic: true,
                color: "#555555".to_owned(),
                ..TextStyleEntry::default()
            },
            divider: DividerStyle::default(),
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
