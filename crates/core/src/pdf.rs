//! MuPDF wrapper. The only place in the workspace that knows about `mupdf`.
//!
//! mupdf 0.8 reports page bounds and text boxes in top-left space already
//! (verified with the `ProseOnly` fixture: a line 60 pt below the top edge comes
//! back with `y0 ~ 51.5`), so no coordinate flip happens here or anywhere else.
//! If a future mupdf version changes that, this module is the only place to fix.

use std::path::Path;

use anyhow::Result;
use mupdf::pdf::{PdfDocument, PdfPage};
use mupdf::{Colorspace, Matrix, TextExtractOptions};

use crate::model::Rect;

pub struct PdfDoc {
    doc: PdfDocument,
}

pub struct Page {
    inner: PdfPage,
    origin: (f32, f32),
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

/// Three bytes per pixel, row-major, no padding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgb8 {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

impl PdfDoc {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Self {
            doc: PdfDocument::open(path)?,
        })
    }

    pub fn page_count(&self) -> Result<usize> {
        Ok(self.doc.page_count()?.max(0) as usize)
    }

    /// Native resolution of a page's largest image; `None` for vector pages.
    pub fn image_dpi(&self, page: usize) -> Result<Option<f32>> {
        self.page(page)?.image_dpi()
    }

    pub fn page(&self, index: usize) -> Result<Page> {
        let fz_page = self.doc.load_page(index as i32)?;
        let inner = PdfPage::try_from(fz_page)?;
        let bounds = inner.bounds()?;
        Ok(Page {
            origin: (bounds.x0, bounds.y0),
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

    /// Origin of the page box. Some PDFs do not start at (0, 0); the render
    /// matrix has to subtract it, otherwise half the page lands outside.
    pub fn origin(&self) -> (f32, f32) {
        self.origin
    }

    /// Page rotation in degrees, as declared by the PDF.
    pub fn rotation(&self) -> i32 {
        self.inner.rotation().unwrap_or(0)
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
        let pixmap = self.render(matrix, Colorspace::device_gray())?;
        let width = pixmap.width();
        let height = pixmap.height();
        let stride = pixmap.stride() as usize;
        let samples = pixmap.samples();

        let mut data = Vec::with_capacity(width as usize * height as usize);
        for row in 0..height as usize {
            let start = row * stride;
            data.extend_from_slice(&samples[start..start + width as usize]);
        }

        Ok(Gray8 {
            width,
            height,
            data,
        })
    }

    /// RGB version of `pixmap`; the caller owns the colour math.
    pub fn pixmap_color(&self, matrix: [f32; 6]) -> Result<Rgb8> {
        let pixmap = self.render(matrix, Colorspace::device_rgb())?;
        let width = pixmap.width();
        let height = pixmap.height();
        let stride = pixmap.stride() as usize;
        let samples = pixmap.samples();
        let row_bytes = width as usize * 3;

        let mut data = Vec::with_capacity(row_bytes * height as usize);
        for row in 0..height as usize {
            let start = row * stride;
            data.extend_from_slice(&samples[start..start + row_bytes]);
        }

        Ok(Rgb8 {
            width,
            height,
            data,
        })
    }

    /// Renders `matrix` and keeps only the top-left `width` x `height` pixels,
    /// which is where a translated region lands. MuPDF always rasterises the
    /// whole page bounding box, so cropping is the caller's job.
    pub fn pixmap_region(&self, matrix: [f32; 6], width: u32, height: u32) -> Result<Gray8> {
        let pixmap = self.render(matrix, Colorspace::device_gray())?;
        let (left, top, width, height) = region_window(&pixmap, width, height)?;

        let stride = pixmap.stride() as usize;
        let samples = pixmap.samples();

        let mut data = Vec::with_capacity(width as usize * height as usize);
        for row in 0..height as usize {
            let start = (top as usize + row) * stride + left as usize;
            data.extend_from_slice(&samples[start..start + width as usize]);
        }

        Ok(Gray8 {
            width,
            height,
            data,
        })
    }

    /// RGB version of `pixmap_region`.
    pub fn pixmap_region_color(
        &self,
        matrix: [f32; 6],
        width: u32,
        height: u32,
    ) -> Result<Rgb8> {
        let pixmap = self.render(matrix, Colorspace::device_rgb())?;
        let (left, top, width, height) = region_window(&pixmap, width, height)?;

        let stride = pixmap.stride() as usize;
        let samples = pixmap.samples();
        let row_bytes = width as usize * 3;

        let mut data = Vec::with_capacity(row_bytes * height as usize);
        for row in 0..height as usize {
            let start = (top as usize + row) * stride + left as usize * 3;
            data.extend_from_slice(&samples[start..start + row_bytes]);
        }

        Ok(Rgb8 {
            width,
            height,
            data,
        })
    }

    fn render(&self, matrix: [f32; 6], colorspace: Colorspace) -> Result<mupdf::Pixmap> {
        // The page box may not start at the origin. The translation has to be
        // scaled by the matrix's linear part, or a scaled page renders offset.
        let (ox, oy) = self.origin;
        let ctm = Matrix::new(
            matrix[0],
            matrix[1],
            matrix[2],
            matrix[3],
            matrix[4] - (matrix[0] * ox + matrix[2] * oy),
            matrix[5] - (matrix[1] * ox + matrix[3] * oy),
        );
        Ok(self.inner.to_pixmap(&ctm, &colorspace, false, false)?)
    }

    /// Native resolution of the page's largest image, in dots per inch.
    /// `None` when the page carries no image.
    pub fn image_dpi(&self) -> Result<Option<f32>> {
        let largest = self
            .inner
            .images()?
            .iter()
            .map(|image| image.width as f32)
            .fold(0.0_f32, f32::max);
        if largest <= 0.0 {
            return Ok(None);
        }
        Ok(Some(largest * 72.0 / self.width.max(1.0)))
    }

    /// Largest image on the page as a fraction of the page area, clamped to 1.
    ///
    /// Approximation: image *pixels* are treated as points (72 dpi) because the
    /// wrapper has no access to where the image is placed. Enough to tell a
    /// scanned page (~190 dpi of image on an A4 page) from a page with a small
    /// photo; Phase 2 replaces it with real placement geometry.
    pub fn image_cover(&self) -> Result<f32> {
        let page_area = (self.width * self.height).max(1.0);
        let largest = self
            .inner
            .images()?
            .iter()
            .map(|image| image.width as f32 * image.height as f32)
            .fold(0.0_f32, f32::max);
        Ok((largest / page_area).min(1.0))
    }
}

/// Where a translated region lands in the rendered page, clipped to it.
fn region_window(
    pixmap: &mupdf::Pixmap,
    width: u32,
    height: u32,
) -> Result<(u32, u32, u32, u32)> {
    let (origin_x, origin_y) = pixmap.origin();
    let left = (-origin_x).max(0) as u32;
    let top = (-origin_y).max(0) as u32;

    if left >= pixmap.width() || top >= pixmap.height() || width == 0 || height == 0 {
        anyhow::bail!(
            "crop starts outside the rendered page (origin {origin_x},{origin_y}, page {}x{})",
            pixmap.width(),
            pixmap.height()
        );
    }

    Ok((
        left,
        top,
        width.min(pixmap.width() - left),
        height.min(pixmap.height() - top),
    ))
}
