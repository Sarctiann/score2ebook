//! One open document in the browser: the PDF, the pages that need OCR, and the
//! review editor once detection has run.

use std::path::Path;

use anyhow::{anyhow, Context, Result};
use score2ebook_core::classify::{classify, probe};
use score2ebook_core::model::PageKind;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::project::{fill_metadata, Settings};
use score2ebook_core::selection::PageSelection;
use score2ebook_ui::editor::{Editor, Persistence};
use score2ebook_ui::progress::Detection;

pub struct Session {
    name: String,
    bytes: Vec<u8>,
    selection: Option<PageSelection>,
}

impl Session {
    /// Opens the bytes and reports which pages the detector will OCR. Nothing
    /// is detected yet: the browser has to recognise those pages first.
    pub fn open(name: &str, bytes: &[u8], pages: Option<String>) -> Result<Session> {
        let selection = pages
            .as_deref()
            .filter(|pages| !pages.trim().is_empty())
            .map(PageSelection::parse)
            .transpose()?;
        let pdf = PdfDoc::open_bytes(bytes, name)?;
        pdf.page_count()?;
        Ok(Session {
            name: name.to_owned(),
            bytes: bytes.to_vec(),
            selection,
        })
    }

    pub fn scanned_pages(&self) -> Result<Vec<u32>> {
        let pdf = PdfDoc::open_bytes(&self.bytes, &self.name)?;
        let total = pdf.page_count()? as u32;
        let mut pages = Vec::new();
        for index in 0..total {
            if self
                .selection
                .as_ref()
                .is_some_and(|selection| !selection.contains(index))
            {
                continue;
            }
            if classify(&probe(&pdf, index as usize)?) == PageKind::Scanned {
                pages.push(index);
            }
        }
        Ok(pages)
    }

    /// The exact raster the detector will OCR for this page.
    pub fn ocr_raster(&self, page: u32) -> Result<(u32, u32, f32, Vec<u8>)> {
        let pdf = PdfDoc::open_bytes(&self.bytes, &self.name)?;
        let (raster, _skew) = score2ebook_core::scan::ocr_source(&pdf, page as usize)?;
        Ok((raster.width, raster.height, raster.scale, raster.data))
    }

    /// Stores the words recognised for a page, in raster pixels.
    pub fn put_words(&self, page: u32, scale: f32, tsv: &str) -> Result<()> {
        if !(scale.is_finite() && scale > 0.0) {
            return Err(anyhow!("the raster scale is missing"));
        }
        let words = score2ebook_core::ocr::words_from_tsv(tsv, scale);
        if words.is_empty() {
            return Err(anyhow!(
                "OCR found no words on page {page}; the scan may be too faint"
            ));
        }
        score2ebook_core::ocr::put_words(page, words);
        Ok(())
    }

    /// Runs detection with the recognised pages in place, then opens the editor.
    pub fn detect(self, store: Box<dyn Persistence>) -> Result<Editor> {
        let detector = PdfDoc::open_bytes(&self.bytes, &self.name)?;
        let detection = Detection::run_inline(
            detector,
            Settings::default().to_options(),
            self.selection.clone(),
        );
        let Some((mut doc, mode)) = detection.take_final() else {
            return Err(anyhow!(
                "{}",
                detection
                    .error()
                    .unwrap_or_else(|| "detection produced no document".to_owned())
            ));
        };
        fill_metadata(&mut doc, Path::new(&self.name));
        let mut settings = Settings::default();
        settings.detection_mode = mode;

        let pdf = PdfDoc::open_bytes(&self.bytes, &self.name)?;
        Ok(Editor::new(pdf, doc, settings, None, None)
            .with_selection(self.selection)
            .with_source_bytes(self.bytes)
            .with_persistence(store))
    }

    /// Rebuilds the editor from a saved project: no detection, no waiting.
    pub fn restore(
        name: &str,
        bytes: &[u8],
        project: &str,
        store: Box<dyn Persistence>,
    ) -> Result<Editor> {
        let parsed: score2ebook_core::project::Project = serde_json::from_str(project)
            .context("reading the saved project")?;
        let pdf = PdfDoc::open_bytes(bytes, name)?;
        Ok(Editor::new(pdf, parsed.doc, parsed.settings, None, None)
            .with_source_bytes(bytes.to_vec())
            .with_ui(parsed.ui)
            .with_persistence(store))
    }
}
