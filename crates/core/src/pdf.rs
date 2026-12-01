//! MuPDF wrapper. The only place in the workspace that knows about `mupdf`.
//!
//! Every rect leaving this module is in PDF points with a top-left origin and
//! `y` growing downward; the flip happens here and nowhere else.

use std::path::Path;

use anyhow::Result;
use mupdf::{Colorspace, Document, Matrix, TextExtractOptions};

use crate::model::Rect;

pub struct PdfDoc {
    doc: Document,
}

pub struct Page {
    inner: mupdf::Page,
    width: f32,
    height: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub rect: Rect,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gray8 {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl PdfDoc {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Self {
            doc: Document::open(path)?,
        })
    }

    pub fn page_count(&self) -> usize {
        self.doc.page_count().unwrap_or(0).max(0) as usize
    }

    pub fn page(&self, index: usize) -> Result<Page> {
        let inner = self.doc.load_page(index as i32)?;
        let bounds = inner.bounds()?;
        Ok(Page {
            width: bounds.x1 - bounds.x0,
            height: bounds.y1 - bounds.y0,
            inner,
        })
    }
}

impl Page {
    pub fn size(&self) -> (f32, f32) {
        (self.width, self.height)
    }

    pub fn words(&self) -> Result<Vec<Word>> {
        let words = self.inner.words(TextExtractOptions::default())?;
        Ok(words
            .into_iter()
            .map(|w| Word {
                text: w.text,
                rect: Rect::new(w.bounds.x0, w.bounds.y0, w.bounds.x1, w.bounds.y1),
            })
            .collect())
    }

    pub fn pixmap(&self, matrix: [f32; 6]) -> Result<Gray8> {
        let ctm = Matrix::new(matrix[0], matrix[1], matrix[2], matrix[3], matrix[4], matrix[5]);
        let pixmap = self
            .inner
            .to_pixmap(&ctm, &Colorspace::device_gray(), false, false)?;

        let width = pixmap.width();
        let height = pixmap.height();
        let stride = pixmap.stride() as usize;
        let row_bytes = width as usize;
        let samples = pixmap.samples();

        let mut data = Vec::with_capacity(row_bytes * height as usize);
        for row in 0..height as usize {
            let start = row * stride;
            data.extend_from_slice(&samples[start..start + row_bytes]);
        }

        Ok(Gray8 {
            width,
            height,
            data,
        })
    }
}

// mupdf 0.8 reports text boxes in top-left device space already (verified with
// the `ProseOnly` fixture: a line 60 pt below the top edge comes back with
// y0 ~ 51.5), so no coordinate flip is applied here or anywhere else. If a
// future mupdf version changes that, this module is the only place to fix.
