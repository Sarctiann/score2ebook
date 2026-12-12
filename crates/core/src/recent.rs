//! Start-screen memory: the recently opened documents and the last directory
//! used in a file dialog.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::project::UiSettings;

/// How many entries the recent list keeps.
pub const MAX_RECENT: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub path: String,
    /// Seconds since the Unix epoch, for the relative time in the UI.
    #[serde(default)]
    pub opened_at: u64,
    /// The document page index the user last saw, if it was recorded.
    #[serde(default)]
    pub last_page: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RecentState {
    #[serde(default)]
    pub recent: Vec<Entry>,
    #[serde(default)]
    pub last_dir: Option<String>,
    /// App-wide view preferences: they apply to every document.
    #[serde(default)]
    pub ui: UiSettings,
}

/// `recent.json` next to the settings file; tests can redirect it with
/// `SCORE2EBOOK_CONFIG_DIR`.
pub fn state_path() -> Option<PathBuf> {
    super::project::settings_path().map(|path| path.with_file_name("recent.json"))
}

pub fn load() -> RecentState {
    state_path().map_or_else(RecentState::default, |path| load_at(&path))
}

/// Reads the state at an explicit path; a missing or unreadable file is empty.
pub fn load_at(path: &Path) -> RecentState {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// The canonical path string used as the key of a recent entry.
pub fn canonical_key(path: &Path) -> String {
    // macOS exposes /var as a symlink to /private/var; canonicalising keeps the
    // same file from appearing twice.
    path.canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .display()
        .to_string()
}

impl RecentState {
    pub fn save(&self) -> Result<()> {
        let Some(path) = state_path() else {
            return Ok(());
        };
        self.save_at(&path)
    }

    /// Writes through a sibling temp file, so a crash never leaves a half
    /// written recent list.
    pub fn save_at(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).context("creating the config directory")?;
        }
        let json = serde_json::to_vec_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json).with_context(|| format!("writing {}", tmp.display()))?;
        std::fs::rename(&tmp, path).with_context(|| format!("moving {} into place", tmp.display()))
    }

    /// Puts `path` first, dropping duplicates and keeping the list short. The
    /// page recorded for that path survives the move.
    pub fn remember(&mut self, path: &Path) {
        let text = canonical_key(path);
        let last_page = self
            .recent
            .iter()
            .find(|entry| entry.path == text)
            .and_then(|entry| entry.last_page);
        self.recent.retain(|entry| entry.path != text);
        self.recent.insert(
            0,
            Entry {
                path: text,
                opened_at: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|elapsed| elapsed.as_secs())
                    .unwrap_or(0),
                last_page,
            },
        );
        self.recent.truncate(MAX_RECENT);
    }

    pub fn forget(&mut self, path: &str) {
        let key = canonical_key(Path::new(path));
        self.recent
            .retain(|entry| entry.path != path && entry.path != key);
    }

    /// The page last seen in a document, when it has a recent entry.
    pub fn last_page(&self, path: &Path) -> Option<u32> {
        let key = canonical_key(path);
        self.recent
            .iter()
            .find(|entry| entry.path == key)
            .and_then(|entry| entry.last_page)
    }

    /// Updates a known entry; an unknown path is never inserted, so temporary
    /// uploads do not grow the recent list.
    pub fn set_page(&mut self, path: &Path, page: u32) -> bool {
        let key = canonical_key(path);
        if let Some(entry) = self.recent.iter_mut().find(|entry| entry.path == key) {
            entry.last_page = Some(page);
            true
        } else {
            false
        }
    }

    /// The directory a file dialog should open in: the last one used, then the
    /// caller's fallback.
    pub fn dialog_dir(&self, fallback: PathBuf) -> PathBuf {
        self.last_dir
            .as_ref()
            .map(PathBuf::from)
            .filter(|dir| dir.is_dir())
            .unwrap_or(fallback)
    }

    pub fn remember_dir(&mut self, dir: &Path) {
        self.last_dir = Some(dir.display().to_string());
    }
}

/// Writes the global UI and one document's page into the recent state.
///
/// The store keeps the config path and the canonical source key, so an editor
/// never has to know where the config lives. A missing entry makes the page
/// update a no-op, which keeps temporary uploads out of the recent list.
#[derive(Debug, Clone)]
pub struct ViewStore {
    path: PathBuf,
    key: Option<String>,
}

impl ViewStore {
    pub fn new(path: PathBuf, key: Option<String>) -> Self {
        Self { path, key }
    }

    pub fn save(&self, ui: &UiSettings, page: Option<u32>) -> Result<()> {
        let mut state = load_at(&self.path);
        state.ui = ui.clone();
        if let (Some(key), Some(page)) = (&self.key, page) {
            state.set_page(Path::new(key), page);
        }
        state.save_at(&self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembering_preserves_the_last_page() {
        let mut state = RecentState::default();
        let path = Path::new("/tmp/book.pdf");
        state.remember(path);
        state.set_page(path, 7);
        state.remember(path);
        assert_eq!(state.last_page(path), Some(7));
    }

    #[test]
    fn setting_a_page_only_updates_known_entries() {
        let mut state = RecentState::default();
        let ghost = Path::new("/tmp/ghost.pdf");
        assert!(!state.set_page(ghost, 3));
        assert_eq!(state.last_page(ghost), None);

        let path = Path::new("/tmp/book.pdf");
        state.remember(path);
        assert!(state.set_page(path, 3));
        assert_eq!(state.last_page(path), Some(3));
    }

    #[test]
    fn the_global_ui_and_the_last_page_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("recent.json");
        let book = Path::new("/tmp/book.pdf");
        let mut state = RecentState::default();
        state.remember(book);
        state.set_page(book, 12);
        state.ui.preset = Some("7".to_owned());
        state.ui.orientation = Some("landscape".to_owned());
        state.save_at(&path).unwrap();

        let loaded = load_at(&path);
        assert_eq!(loaded.last_page(book), Some(12));
        assert_eq!(loaded.ui.preset.as_deref(), Some("7"));
        assert_eq!(loaded.ui.orientation.as_deref(), Some("landscape"));
    }

    #[test]
    fn remembering_moves_an_entry_to_the_front_and_caps_the_list() {
        let mut state = RecentState::default();
        for index in 0..(MAX_RECENT + 3) {
            state.remember(Path::new(&format!("/tmp/book{index}.pdf")));
        }
        assert_eq!(state.recent.len(), MAX_RECENT);
        assert!(state.recent[0].path.ends_with("book10.pdf"));

        state.remember(Path::new("/tmp/book5.pdf"));
        assert_eq!(state.recent.len(), MAX_RECENT);
        assert!(state.recent[0].path.ends_with("book5.pdf"));
        assert_eq!(
            state
                .recent
                .iter()
                .filter(|entry| entry.path.ends_with("book5.pdf"))
                .count(),
            1
        );
    }

    #[test]
    fn forgetting_removes_the_entry() {
        let mut state = RecentState::default();
        state.remember(Path::new("/tmp/book.pdf"));
        state.forget("/tmp/book.pdf");
        assert!(state.recent.is_empty());
    }

    #[test]
    fn the_dialog_dir_falls_back_when_the_last_one_is_gone() {
        let mut state = RecentState::default();
        state.remember_dir(Path::new("/definitely/not/here"));
        let fallback = PathBuf::from("/tmp");
        assert_eq!(state.dialog_dir(fallback.clone()), fallback);
        state.remember_dir(Path::new("/tmp"));
        assert_eq!(state.dialog_dir(fallback), PathBuf::from("/tmp"));
    }
}
