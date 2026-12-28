//! The `<name>.score2ebook.json` project file: the pipeline's decisions, saved
//! so a re-export never has to re-detect.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::model::{ColorMode, Document, Page};
use crate::pipeline::Options;
use crate::series::SeriesInfo;

pub const PROJECT_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DetectionMode {
    /// Resolve against the selected PDF pages: music if plausible staves are
    /// found, otherwise book. Never stored as the result of a detection run.
    #[default]
    Auto,
    Music,
    Book,
}

/// BCP-47 in the shape the EPUB schema accepts: a two or three letter lowercase
/// primary subtag, then dotless alphanumeric subtags, e.g. `es`, `en`, `pt-BR`.
pub fn is_language_tag(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let Some(primary) = parts.next() else {
        return false;
    };
    if !(2..=3).contains(&primary.len()) || !primary.chars().all(|ch| ch.is_ascii_lowercase()) {
        return false;
    }
    tag.len() <= 35
        && parts.all(|part| {
            (1..=8).contains(&part.len()) && part.chars().all(|ch| ch.is_ascii_alphanumeric())
        })
}

/// Fills the document's source and title from the input path when they are
/// still empty; a project that already carries them keeps its values.
pub fn fill_metadata(document: &mut Document, source: &Path) {
    if document.source.is_empty() {
        document.source = source.display().to_string();
    }
    if document.meta.title.is_empty() {
        document.meta.title = source
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("score2ebook")
            .to_owned();
    }
}

/// Where the app keeps the preferences that outlive a single project:
/// `$XDG_CONFIG_HOME/score2ebook/settings.json`, or `~/.config/...` when unset.
/// `SCORE2EBOOK_CONFIG_DIR` overrides the directory, which keeps tests and
/// portable installs away from the user's home.
pub fn settings_path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("SCORE2EBOOK_CONFIG_DIR") {
        return Some(PathBuf::from(dir).join("settings.json"));
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join("score2ebook").join("settings.json"))
}

/// Reads the stored preferences, falling back to the built-in defaults when the
/// file is absent or unreadable. Preferences never block a conversion.
pub fn load_settings(path: &Path) -> Settings {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Writes the preferences through a sibling temp file, like the project.
pub fn save_settings(path: &Path, settings: &Settings) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let json = serde_json::to_string_pretty(settings)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, path).with_context(|| format!("moving {} into place", tmp.display()))?;
    Ok(())
}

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
    /// BCP-47 tag written as the book's `dc:language` and as `xml:lang` on its
    /// documents. A project setting because it is book metadata the user knows.
    pub language: String,
    pub text: TextStyle,
    #[serde(default)]
    pub detection_mode: DetectionMode,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            target_width_px: 1400,
            dpi: 300.0,
            screen_px_height: 1872,
            color_mode: ColorMode::Grayscale,
            language: "es".to_owned(),
            text: TextStyle::default(),
            detection_mode: DetectionMode::Auto,
        }
    }
}

impl Settings {
    /// Preferences saved by the app, or the built-in defaults.
    pub fn load_default() -> Self {
        settings_path().map_or_else(Self::default, |path| load_settings(&path))
    }

    pub fn to_options(&self) -> Options {
        Options {
            dpi: self.dpi,
            target_width_px: self.target_width_px,
            screen_px_height: self.screen_px_height,
            color_mode: self.color_mode,
            detection_mode: self.detection_mode,
        }
    }
}

/// Preview and UI choices that travel with a project. `Option` keeps old
/// projects readable and lets cookies remain the fallback for a plain PDF.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UiSettings {
    pub preset: Option<String>,
    pub orientation: Option<String>,
    pub fit: Option<bool>,
    pub font_family: Option<String>,
    pub font_size: Option<u32>,
    pub reading_theme: Option<String>,
    /// `"edit"` or `"preview"`; the last mode the user worked in.
    pub mode: Option<String>,
}

impl UiSettings {
    /// True when no preference has ever been stored, so an older project's UI
    /// can be adopted as a one-time migration.
    pub fn is_empty(&self) -> bool {
        self.preset.is_none()
            && self.orientation.is_none()
            && self.fit.is_none()
            && self.font_family.is_none()
            && self.font_size.is_none()
            && self.reading_theme.is_none()
            && self.mode.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranslationInfo {
    pub source_language: String,
    pub target_language: String,
    pub source_bundle: Option<String>,
    pub status: TranslationStatus,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranslationStatus {
    InProgress,
    Complete,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub version: u32,
    pub doc: Document,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub ui: UiSettings,
    #[serde(default)]
    pub series: Option<SeriesInfo>,
    #[serde(default)]
    pub translation: Option<TranslationInfo>,
}

impl Project {
    /// The project as JSON, for callers with no filesystem (the web client
    /// stores it in IndexedDB).
    pub fn to_bytes(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec_pretty(self)?)
    }

    /// Parses a project, refusing a version this build cannot read.
    pub fn from_bytes(bytes: &[u8]) -> Result<Project> {
        let value: serde_json::Value =
            serde_json::from_slice(bytes).context("parsing the project")?;

        let version = value
            .get("version")
            .and_then(|v| v.as_u64())
            .unwrap_or_default();
        if version != u64::from(PROJECT_VERSION) {
            bail!("unsupported project version {version}, expected {PROJECT_VERSION}");
        }

        let mut project: Project = serde_json::from_value(value)?;
        normalize_block_ids(&mut project.doc);
        Ok(project)
    }

    /// Writes pretty JSON through a sibling temp file, so a crash never leaves
    /// a half-written project next to the PDF.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn save(&self, path: &Path) -> Result<()> {
        let json = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json).with_context(|| format!("writing {}", tmp.display()))?;
        std::fs::rename(&tmp, path)
            .with_context(|| format!("moving {} into place", tmp.display()))?;
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn load(path: &Path) -> Result<Project> {
        let bytes =
            std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        Project::from_bytes(&bytes).with_context(|| format!("parsing {}", path.display()))
    }
}

/// How many page snapshots one page keeps. A snapshot is a `Page` clone: text
/// blocks and rectangles, small enough that 40 steps are a few hundred
/// kilobytes per edited page, bounded so a long review pass cannot grow the
/// process without end.
pub const HISTORY_LIMIT: usize = 40;

/// Undo and redo for one page, as whole-page snapshots.
///
/// A snapshot is taken before a mutation and swapped back on undo. Storing the
/// page rather than a per-mutation command means every edit — drag, text,
/// reorder, reclassify, review status — is covered by construction, and the
/// restored page cannot drift from the model. History is session state: it is
/// not written to the project, so reopening a `.S2E` starts with an empty one.
#[derive(Debug, Clone, Default)]
pub struct PageHistory {
    undo: Vec<Page>,
    redo: Vec<Page>,
}

impl PageHistory {
    /// Records the page as it was before a change. Any redo branch is dropped:
    /// after a new change, the future that redo led to no longer applies.
    pub fn record(&mut self, before: Page) {
        self.undo.push(before);
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Swaps the current page for the previous snapshot, keeping the current
    /// one for redo. Returns false when there is nothing to undo.
    pub fn undo(&mut self, current: &mut Page) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        self.redo.push(std::mem::replace(current, previous));
        true
    }

    /// Swaps the current page for the redo snapshot, keeping it for undo.
    pub fn redo(&mut self, current: &mut Page) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push(std::mem::replace(current, next));
        true
    }

    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }
}

/// Assign a unique positive id to every text block of an old project.
///
/// Blocks built by detection already carry ids; this only touches zeros and
/// duplicates, so it is idempotent and safe to call on every open.
pub fn normalize_block_ids(doc: &mut Document) {
    for page in &mut doc.pages {
        let mut seen = std::collections::HashSet::new();
        let mut next = page
            .text
            .iter()
            .chain(page.absorbed.iter())
            .map(|block| block.id)
            .max()
            .unwrap_or(0)
            + 1;
        for block in page.text.iter_mut().chain(page.absorbed.iter_mut()) {
            if block.id == 0 || !seen.insert(block.id) {
                block.id = next;
                next += 1;
                seen.insert(block.id);
            }
        }
    }
}
