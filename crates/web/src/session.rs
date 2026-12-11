//! One open document in the browser: detection, then the review editor.

use std::path::Path;

use anyhow::{anyhow, Result};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::project::{fill_metadata, Settings};
use score2ebook_core::selection::PageSelection;
use score2ebook_ui::editor::Editor;
use score2ebook_ui::progress::Detection;

pub struct Session {
    editor: Editor,
}

impl Session {
    pub fn open(name: &str, bytes: &[u8], pages: Option<String>) -> Result<Session> {
        let selection = pages
            .as_deref()
            .filter(|pages| !pages.trim().is_empty())
            .map(PageSelection::parse)
            .transpose()?;

        let detector = PdfDoc::open_bytes(bytes, name)?;
        let detection = Detection::run_inline(
            detector,
            Settings::default().to_options(),
            selection.clone(),
        );
        let Some(mut doc) = detection.take_final() else {
            return Err(anyhow!(
                "{}",
                detection
                    .error()
                    .unwrap_or_else(|| "detection produced no document".to_owned())
            ));
        };
        fill_metadata(&mut doc, Path::new(name));

        let pdf = PdfDoc::open_bytes(bytes, name)?;
        let editor = Editor::new(pdf, doc, Settings::default(), None, None)
            .with_selection(selection)
            .with_source_bytes(bytes.to_vec());
        Ok(Session { editor })
    }

    /// Rebuilds the editor from a saved project: no detection, no waiting.
    pub fn restore(name: &str, bytes: &[u8], project: &str) -> Result<Session> {
        let parsed: score2ebook_core::project::Project = serde_json::from_str(project)
            .map_err(|error| anyhow!("reading the saved project: {error}"))?;
        let pdf = PdfDoc::open_bytes(bytes, name)?;
        let editor = Editor::new(pdf, parsed.doc, parsed.settings, None, None)
            .with_source_bytes(bytes.to_vec())
            .with_ui(parsed.ui);
        Ok(Session { editor })
    }

    pub fn editor_mut(&mut self) -> &mut Editor {
        &mut self.editor
    }
}
