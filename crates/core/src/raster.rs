//! Page raster: the binarisation source for every geometric detector.

use anyhow::Result;

use crate::model::Rect;
use crate::pdf::PdfDoc;

/// Vector pages are crisp: anything darker than this is ink.
pub const VECTOR_INK_THRESHOLD: u8 = 160;
/// Scans fade toward the paper; light staff lines need a looser threshold.
pub const SCAN_INK_THRESHOLD: u8 = 200;

#[derive(Debug, Clone, PartialEq)]
pub struct Raster {
    pub width: u32,
    pub height: u32,
    /// 8-bit grayscale, one byte per pixel, stride = width.
    pub data: Vec<u8>,
    pub dpi: f32,
    /// Pixels per PDF point.
    pub scale: f32,
    /// Pixels darker than this are ink; scans use a looser value.
    pub ink_threshold: u8,
}

impl Raster {
    pub fn is_ink(&self, x: u32, y: u32) -> bool {
        self.data[(y * self.width + x) as usize] < self.ink_threshold
    }

    /// Fraction of the page covered by dark rows that are mostly dark. A
    /// shaded panel fills most of a row; a staff line or text does not.
    pub fn filled_fraction(&self) -> f32 {
        let width = self.width.max(1) as u64;
        let total = width * self.height.max(1) as u64;
        let mut filled = 0u64;

        for y in 0..self.height {
            let start = (y * self.width) as usize;
            let dark = self.data[start..start + self.width as usize]
                .iter()
                .filter(|&&value| value < self.ink_threshold)
                .count() as u64;
            if dark as f32 / width as f32 > 0.25 {
                filled += dark;
            }
        }

        filled as f32 / total.max(1) as f32
    }

    /// Ink pixel count per raster row inside `region` (PDF points).
    pub fn ink_rows(&self, region: Rect) -> Vec<u32> {
        let (x0, y0, x1, y1) = self.pixel_bounds(region);
        let mut rows = Vec::with_capacity((y1 - y0) as usize);
        for y in y0..y1 {
            let mut count = 0u32;
            for x in x0..x1 {
                if self.is_ink(x, y) {
                    count += 1;
                }
            }
            rows.push(count);
        }
        rows
    }

    /// Ink pixel count per raster column inside `region` (PDF points).
    pub fn ink_columns(&self, region: Rect) -> Vec<u32> {
        let (x0, y0, x1, y1) = self.pixel_bounds(region);
        let mut columns = vec![0u32; (x1 - x0) as usize];
        for y in y0..y1 {
            for x in x0..x1 {
                if self.is_ink(x, y) {
                    columns[(x - x0) as usize] += 1;
                }
            }
        }
        columns
    }

    /// Clamps a PDF-point rect to the raster and converts it to pixel bounds.
    pub fn pixel_bounds(&self, region: Rect) -> (u32, u32, u32, u32) {
        let x0 = (region.x0 * self.scale).floor().max(0.0) as u32;
        let y0 = (region.y0 * self.scale).floor().max(0.0) as u32;
        let x1 = (region.x1 * self.scale).ceil().min(self.width as f32) as u32;
        let y1 = (region.y1 * self.scale).ceil().min(self.height as f32) as u32;
        (x0.min(x1), y0.min(y1), x1, y1)
    }
}

pub fn page_raster(pdf: &PdfDoc, page: usize, dpi: f32) -> Result<Raster> {
    let scale = dpi / 72.0;
    let image = pdf.page(page)?.pixmap([scale, 0.0, 0.0, scale, 0.0, 0.0])?;
    Ok(Raster {
        width: image.width,
        height: image.height,
        data: image.data,
        dpi,
        scale,
        ink_threshold: VECTOR_INK_THRESHOLD,
    })
}
