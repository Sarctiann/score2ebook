//! Start-screen memory: the recently opened documents and the last directory
//! used in a file dialog.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// How many entries the recent list keeps.
pub const MAX_RECENT: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub path: String,
    /// Seconds since the Unix epoch, for the relative time in the UI.
    #[serde(default)]
    pub opened_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RecentState {
    #[serde(default)]
    pub recent: Vec<Entry>,
    #[serde(default)]
    pub last_dir: Option<String>,
}

/// `recent.json` next to the settings file; tests can redirect it with
/// `SCORE2EBOOK_CONFIG_DIR`.
pub fn state_path() -> Option<PathBuf> {
    super::project::settings_path().map(|path| path.with_file_name("recent.json"))
}

pub fn load() -> RecentState {
    let Some(path) = state_path() else {
        return RecentState::default();
    };
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

impl RecentState {
    pub fn save(&self) -> Result<()> {
        let Some(path) = state_path() else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).context("creating the config directory")?;
        }
        std::fs::write(&path, serde_json::to_vec_pretty(self)?)
            .with_context(|| format!("writing {}", path.display()))
    }

    /// Puts `path` first, dropping duplicates and keeping the list short.
    pub fn remember(&mut self, path: &Path) {
        // macOS exposes /var as a symlink to /private/var; canonicalising
        // keeps the same file from appearing twice.
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let text = canonical.display().to_string();
        self.recent.retain(|entry| entry.path != text);
        self.recent.insert(
            0,
            Entry {
                path: text,
                opened_at: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|elapsed| elapsed.as_secs())
                    .unwrap_or(0),
            },
        );
        self.recent.truncate(MAX_RECENT);
    }

    pub fn forget(&mut self, path: &str) {
        self.recent.retain(|entry| entry.path != path);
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

#[cfg(test)]
mod tests {
    use super::*;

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
