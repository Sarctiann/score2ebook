//! Native backend over the `mupdf` crate.
//!
//! mupdf 0.8 reports page bounds and text boxes in top-left space already
//! (verified with the `ProseOnly` fixture: a line 60 pt below the top edge comes
//! back with `y0 ~ 51.5`), so no coordinate flip happens here or anywhere else.
//! If a future mupdf version changes that, this module is the only place to fix.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use anyhow::Result;
use mupdf::pdf::{PdfDocument, PdfPage};
use mupdf::text_page::TextBlockType;
use mupdf::{
    ColorParams, Colorspace, Device, Image, Matrix, NativeDevice, Outline, TextCharFlags,
    TextExtractOptions,
};

use crate::model::Rect;
use crate::pdf::{
    is_bold_font_name, is_italic_font_name, is_math_font, is_monospace_font, DrawingGroup, Gray8,
    ImageRect, Rgb8, Word, WordStyle,
};

pub struct PdfDoc {
    doc: PdfDocument,
}

pub struct Page {
    inner: PdfPage,
    origin: (f32, f32),
    width: f32,
    height: f32,
}

#[cfg(not(windows))]
fn open_document(path: &Path) -> std::result::Result<PdfDocument, mupdf::Error> {
    PdfDocument::open(path)
}

#[cfg(windows)]
fn open_document(path: &Path) -> std::result::Result<PdfDocument, mupdf::Error> {
    // mupdf wraps a UTF-8 `str` on Windows and implements `AsRef<FilePath>` for
    // `Path` only on Unix, so pass the lossy string.
    let text = path.to_string_lossy();
    PdfDocument::open(text.as_ref())
}

impl PdfDoc {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Self {
            doc: open_document(path)?,
        })
    }

    pub fn page_count(&self) -> Result<usize> {
        Ok(self.doc.page_count()?.max(0) as usize)
    }

    /// Chapter marks from the PDF outline, flattened depth-first. Entries on
    /// the same page join the way two headings on one page do.
    pub fn outline_marks(&self) -> Result<Vec<(u32, String)>> {
        fn walk(items: &[Outline], flat: &mut Vec<(u32, String)>) {
            for item in items {
                if let Some(dest) = &item.dest {
                    let title = item.title.trim();
                    if !title.is_empty() {
                        flat.push((dest.loc.page_number, title.to_owned()));
                    }
                }
                walk(&item.down, flat);
            }
        }

        let mut flat = Vec::new();
        walk(&self.doc.outlines()?, &mut flat);

        let mut marks: Vec<(u32, String)> = Vec::new();
        for (page, title) in flat {
            if let Some(last) = marks.last_mut() {
                if last.0 == page {
                    last.1.push_str(" — ");
                    last.1.push_str(&title);
                    continue;
                }
            }
            marks.push((page, title));
        }
        Ok(marks)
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
        let text_page = self
            .inner
            .to_text_page(TextExtractOptions::default().flags)?;
        let mut words = Vec::new();
        for block in text_page.blocks() {
            if block.r#type() != TextBlockType::Text {
                continue;
            }
            for line in block.lines() {
                let mut current = PendingWord::default();
                for ch in line.chars() {
                    let Some(value) = ch.char() else {
                        continue;
                    };
                    if value.is_whitespace() {
                        if !current.text.is_empty() {
                            words.push(current.finish());
                            current = PendingWord::default();
                        }
                        continue;
                    }

                    let char_bounds = mupdf::Rect::from(ch.quad());
                    current.bounds = Some(match current.bounds {
                        Some(bounds) => bounds.union(&char_bounds),
                        None => char_bounds,
                    });
                    current.text.push(value);
                    let font = ch.font();
                    let name = font
                        .as_ref()
                        .map(|font| font.name().to_owned())
                        .unwrap_or_default();
                    let flags = ch.flags();
                    current.bold |= flags.contains(TextCharFlags::BOLD)
                        || font.as_ref().is_some_and(|font| font.is_bold())
                        || is_bold_font_name(&name);
                    current.italic |= font.as_ref().is_some_and(|font| font.is_italic())
                        || is_italic_font_name(&name);
                    current.monospace |= is_monospace_font(&name);
                    current.math_font |= is_math_font(&name);
                    current.size_sum += ch.size();
                    current.size_count += 1.0;
                    current.baseline_sum += ch.origin().y;
                }
                if !current.text.is_empty() {
                    words.push(current.finish());
                }
            }
        }
        Ok(words)
    }

    /// Every painted image and image mask, as a top-left page-point box.
    ///
    /// Placement is not part of `images()`; it comes from replaying the page on
    /// a device that records `fill_image` transforms. Duplicates (one image
    /// painted twice in the same place) are dropped.
    pub fn image_rects(&self) -> Result<Vec<ImageRect>> {
        #[derive(Clone)]
        struct Collector {
            rects: Rc<RefCell<Vec<ImageRect>>>,
            origin: (f32, f32),
        }

        impl Collector {
            fn push(&self, image: &Image, cmt: Matrix) {
                let (ox, oy) = self.origin;
                let mut x0 = f32::INFINITY;
                let mut y0 = f32::INFINITY;
                let mut x1 = f32::NEG_INFINITY;
                let mut y1 = f32::NEG_INFINITY;
                for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                    let tx = cmt.a * x + cmt.c * y + cmt.e;
                    let ty = cmt.b * x + cmt.d * y + cmt.f;
                    x0 = x0.min(tx);
                    y0 = y0.min(ty);
                    x1 = x1.max(tx);
                    y1 = y1.max(ty);
                }
                self.rects.borrow_mut().push(ImageRect {
                    rect: Rect::new(x0 - ox, y0 - oy, x1 - ox, y1 - oy),
                    width_px: image.width(),
                    height_px: image.height(),
                });
            }
        }

        impl NativeDevice for Collector {
            fn fill_image(&mut self, image: &Image, cmt: Matrix, _alpha: f32, _cp: ColorParams) {
                self.push(image, cmt);
            }

            fn fill_image_mask(
                &mut self,
                image: &Image,
                cmt: Matrix,
                _color_space: &Colorspace,
                _color: &[f32],
                _alpha: f32,
                _cp: ColorParams,
            ) {
                self.push(image, cmt);
            }
        }

        let collector = Collector {
            rects: Rc::new(RefCell::new(Vec::new())),
            origin: self.origin,
        };
        let shared = Rc::clone(&collector.rects);
        let device = Device::from_native(collector)?;
        self.inner.run(&device, &Matrix::IDENTITY)?;
        drop(device);

        let mut rects: Vec<ImageRect> = Vec::new();
        for candidate in shared.borrow().iter() {
            let duplicate = rects.iter().any(|seen| {
                (seen.rect.x0 - candidate.rect.x0).abs() < 0.01
                    && (seen.rect.y0 - candidate.rect.y0).abs() < 0.01
                    && (seen.rect.x1 - candidate.rect.x1).abs() < 0.01
                    && (seen.rect.y1 - candidate.rect.y1).abs() < 0.01
            });
            if !duplicate {
                rects.push(*candidate);
            }
        }
        Ok(rects)
    }

    /// Every vector path painted on the page, in top-left page points.
    pub fn drawing_groups(&self) -> Result<Vec<DrawingGroup>> {
        let (ox, oy) = self.origin;
        Ok(self
            .inner
            .drawings()?
            .into_iter()
            .map(|drawing| DrawingGroup {
                rect: Rect::new(
                    drawing.rect.x0 - ox,
                    drawing.rect.y0 - oy,
                    drawing.rect.x1 - ox,
                    drawing.rect.y1 - oy,
                ),
                items: drawing.items.len(),
                filled: drawing.fill.is_some(),
                stroked: drawing.color.is_some(),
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
    pub fn pixmap_region_color(&self, matrix: [f32; 6], width: u32, height: u32) -> Result<Rgb8> {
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

#[derive(Default)]
struct PendingWord {
    text: String,
    bounds: Option<mupdf::Rect>,
    bold: bool,
    italic: bool,
    monospace: bool,
    math_font: bool,
    size_sum: f32,
    size_count: f32,
    baseline_sum: f32,
}

impl PendingWord {
    fn finish(self) -> Word {
        let bounds = self.bounds.expect("a pending word has bounds");
        Word {
            text: self.text,
            rect: Rect::new(bounds.x0, bounds.y0, bounds.x1, bounds.y1),
            style: WordStyle {
                font_size: if self.size_count > 0.0 {
                    self.size_sum / self.size_count
                } else {
                    0.0
                },
                bold: self.bold,
                italic: self.italic,
                monospace: self.monospace,
                math_font: self.math_font,
                baseline_y: if self.size_count > 0.0 {
                    self.baseline_sum / self.size_count
                } else {
                    bounds.y1
                },
            },
        }
    }
}

/// Where a translated region lands in the rendered page, clipped to it.
fn region_window(pixmap: &mupdf::Pixmap, width: u32, height: u32) -> Result<(u32, u32, u32, u32)> {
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
