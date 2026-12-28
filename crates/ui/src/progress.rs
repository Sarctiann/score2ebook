//! Shared detection progress: pages published by the worker, the final
//! document and the counters the editor reports.

use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use score2ebook_core::model::{Document, Page};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages_resolved, Options};
use score2ebook_core::project::DetectionMode;
use score2ebook_core::selection::PageSelection;

#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Detecting,
    Ready,
    Failed,
}

pub struct Detection {
    total: usize,
    done: AtomicUsize,
    state: AtomicU8,
    pages: Mutex<Vec<Page>>,
    final_doc: Mutex<Option<(Document, DetectionMode)>>,
    error: Mutex<Option<String>>,
}

impl Detection {
    const DETECTING: u8 = 0;
    const READY: u8 = 1;
    const FAILED: u8 = 2;

    pub fn new(total: usize) -> Arc<Self> {
        Arc::new(Self {
            total,
            done: AtomicUsize::new(0),
            state: AtomicU8::new(Self::DETECTING),
            pages: Mutex::new(Vec::new()),
            final_doc: Mutex::new(None),
            error: Mutex::new(None),
        })
    }

    pub fn page(&self, page: Page) {
        if self.state() != State::Detecting {
            return;
        }
        self.pages.lock().unwrap().push(page);
        self.done.fetch_add(1, Ordering::SeqCst);
    }

    pub fn finish(&self, doc: Document, mode: DetectionMode) {
        *self.final_doc.lock().unwrap() = Some((doc, mode));
        self.state.store(Self::READY, Ordering::SeqCst);
    }

    pub fn fail(&self, message: String) {
        *self.error.lock().unwrap() = Some(message);
        self.state.store(Self::FAILED, Ordering::SeqCst);
    }

    pub fn total(&self) -> usize {
        self.total
    }

    pub fn done(&self) -> usize {
        self.done.load(Ordering::SeqCst)
    }

    pub fn state(&self) -> State {
        match self.state.load(Ordering::SeqCst) {
            Self::READY => State::Ready,
            Self::FAILED => State::Failed,
            _ => State::Detecting,
        }
    }

    pub fn error(&self) -> Option<String> {
        self.error.lock().unwrap().clone()
    }

    pub fn take_pages(&self) -> Vec<Page> {
        std::mem::take(&mut *self.pages.lock().unwrap())
    }

    pub fn take_final(&self) -> Option<(Document, DetectionMode)> {
        self.final_doc.lock().unwrap().take()
    }

    /// Runs detection on the calling thread. The browser client has no
    /// threads; it keeps the same observable state.
    pub fn run_inline(
        pdf: PdfDoc,
        options: Options,
        selection: Option<PageSelection>,
    ) -> Arc<Self> {
        let total = pdf.page_count().unwrap_or_default();
        let detection = Self::new(total);
        let result =
            detect_pages_resolved(&pdf, &options, selection.as_ref(), &mut |page| {
                detection.page(page.clone());
            });
        match result {
            Ok(detected) => detection.finish(detected.doc, detected.mode),
            Err(error) => detection.fail(format!("{error:#}")),
        }
        detection
    }

    /// Starts the worker; it opens its own document because MuPDF state is not
    /// shared across threads.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn start(
        path: PathBuf,
        options: Options,
        selection: Option<PageSelection>,
        total: usize,
    ) -> Arc<Self> {
        let detection = Self::new(total);
        let handle = detection.clone();
        std::thread::spawn(move || {
            let result = PdfDoc::open(&path).and_then(|pdf| {
                detect_pages_resolved(&pdf, &options, selection.as_ref(), &mut |page| {
                    handle.page(page.clone());
                })
            });
            match result {
                Ok(detected) => handle.finish(detected.doc, detected.mode),
                Err(error) => handle.fail(format!("{error:#}")),
            }
        });
        detection
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use score2ebook_core::model::{Meta, PageKind};

    fn page(index: u32) -> Page {
        Page {
            index,
            size: (595.0, 842.0),
            kind: PageKind::Vector,
            columns: vec![],
            text: vec![],
            systems: vec![],
            regions: vec![],
            absorbed_blocks: 0,
            absorbed: vec![],
            skew_deg: 0.0,
            findings: vec![],
            review: score2ebook_core::model::ReviewStatus::Pending,
            flow: None,
            translation: None,
            text_repair: None,
        }
    }

    fn document() -> Document {
        Document {
            source: String::new(),
            meta: Meta {
                title: "T".to_owned(),
                author: None,
            },
            pages: vec![page(0)],
            chapters: vec![],
        }
    }

    #[test]
    fn counts_pages_until_the_final_document_arrives() {
        let detection = Detection::new(2);
        assert_eq!(detection.state(), State::Detecting);
        detection.page(page(0));
        assert_eq!(detection.done(), 1);
        assert_eq!(detection.total(), 2);
        assert_eq!(detection.take_pages().len(), 1);
        assert!(detection.take_pages().is_empty());
        detection.finish(document(), DetectionMode::Book);
        assert_eq!(detection.state(), State::Ready);
        let (_, mode) = detection.take_final().unwrap();
        assert_eq!(mode, DetectionMode::Book);
    }

    #[test]
    fn a_failure_keeps_its_message() {
        let detection = Detection::new(1);
        detection.fail("boom".to_owned());
        assert_eq!(detection.state(), State::Failed);
        assert_eq!(detection.error().as_deref(), Some("boom"));
    }
}
