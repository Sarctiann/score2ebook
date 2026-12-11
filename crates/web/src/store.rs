//! Autosave: every edit serialises the project into a slot the worker drains
//! and writes to IndexedDB. IndexedDB is asynchronous and the editor is not,
//! so the two meet at that slot.

use std::sync::{Arc, Mutex};

use anyhow::Result;

use score2ebook_core::project::{Project, Settings};
use score2ebook_ui::editor::Persistence;

#[derive(Clone, Default)]
pub struct DraftStore {
    latest: Arc<Mutex<Option<String>>>,
}

impl DraftStore {
    /// The newest project JSON, once. `None` means nothing changed since the
    /// last drain.
    pub fn take(&self) -> Option<String> {
        self.latest.lock().ok().and_then(|mut slot| slot.take())
    }
}

impl Persistence for DraftStore {
    fn save_project(&self, project: &Project) -> Result<()> {
        let json = serde_json::to_string(project)?;
        if let Ok(mut slot) = self.latest.lock() {
            *slot = Some(json);
        }
        Ok(())
    }

    fn save_settings(&self, _settings: &Settings) {}
}
