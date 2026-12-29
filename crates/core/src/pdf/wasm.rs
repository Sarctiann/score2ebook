//! wasm backend over MuPDF.js.
//!
//! Every call is synchronous: MuPDF.js renders and extracts on the calling
//! thread, so the detector sees the same data the native backend gives it.
//! Values cross the boundary as JSON except pixel buffers, which stay a
//! `Uint8Array` on the JavaScript side and are copied straight into a `Vec`.

use anyhow::{anyhow, bail, Context, Result};
use js_sys::{Array, Uint8Array};
use wasm_bindgen::prelude::*;

use crate::model::Rect;
use crate::pdf::{DrawingGroup, Gray8, ImageRect, Rgb8, Word, WordStyle};

#[wasm_bindgen(module = "/js/engine.js")]
extern "C" {
    fn s2e_open(bytes: &[u8], name: &str) -> u32;
    fn s2e_close(handle: u32);
    fn s2e_page_count(handle: u32) -> u32;
    /// `{"origin": [x, y], "size": [w, h], "rotation": n}`
    fn s2e_page_info(handle: u32, page: u32) -> String;
    /// `[{"text": "...", "rect": [x0, y0, x1, y1]}]`
    fn s2e_words(handle: u32, page: u32) -> String;
    fn s2e_drawings(handle: u32, page: u32) -> String;
    fn s2e_images(handle: u32, page: u32) -> String;
    /// `[width, height, x, y, Uint8Array]`
    fn s2e_render(handle: u32, page: u32, matrix: &[f32], gray: bool) -> Array;
    /// `{"max_width": w, "max_height": h}`
    fn s2e_image_extent(handle: u32, page: u32) -> String;
    /// `[[page, title]]`
    fn s2e_outline(handle: u32) -> String;
}

pub struct PdfDoc {
    handle: u32,
}

pub struct Page {
    handle: u32,
    index: u32,
    origin: (f32, f32),
    width: f32,
    height: f32,
    rotation: i32,
}

impl Drop for PdfDoc {
    fn drop(&mut self) {
        s2e_close(self.handle);
    }
}

impl PdfDoc {
    pub fn open_bytes(bytes: &[u8], name: &str) -> Result<Self> {
        let handle = s2e_open(bytes, name);
        if handle == 0 {
            bail!("the document could not be opened");
        }
        Ok(Self { handle })
    }

    pub fn page_count(&self) -> Result<usize> {
        Ok(s2e_page_count(self.handle) as usize)
    }

    pub fn outline_marks(&self) -> Result<Vec<(u32, String)>> {
        let text = s2e_outline(self.handle);
        let value: serde_json::Value =
            serde_json::from_str(&text).context("reading the outline")?;
        let mut marks: Vec<(u32, String)> = Vec::new();
        for entry in value.as_array().context("outline is not a list")? {
            let page = entry[0].as_u64().context("outline page")? as u32;
            let title = entry[1].as_str().context("outline title")?.to_owned();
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

    pub fn image_dpi(&self, page: usize) -> Result<Option<f32>> {
        self.page(page)?.image_dpi()
    }

    pub fn page(&self, index: usize) -> Result<Page> {
        let info: serde_json::Value = serde_json::from_str(&s2e_page_info(
            self.handle,
            index as u32,
        ))
        .context("reading the page box")?;
        let number = |value: &serde_json::Value| -> Result<f32> {
            value.as_f64().map(|n| n as f32).context("page number")
        };
        let origin = info["origin"].as_array().context("origin")?;
        let size = info["size"].as_array().context("size")?;
        Ok(Page {
            handle: self.handle,
            index: index as u32,
            origin: (number(&origin[0])?, number(&origin[1])?),
            width: number(&size[0])?,
            height: number(&size[1])?,
            rotation: info["rotation"].as_i64().unwrap_or(0) as i32,
        })
    }
}

impl Page {
    pub fn size(&self) -> (f32, f32) {
        (self.width, self.height)
    }

    pub fn origin(&self) -> (f32, f32) {
        self.origin
    }

    pub fn rotation(&self) -> i32 {
        self.rotation
    }

    pub fn words(&self) -> Result<Vec<Word>> {
        let text = s2e_words(self.handle, self.index);
        let value: serde_json::Value = serde_json::from_str(&text).context("reading words")?;
        let mut words = Vec::new();
        for entry in value.as_array().context("words are not a list")? {
            let rect = rect_from(&entry["rect"])?;
            // MuPDF.js gives no per-word font metadata; geometry is the
            // conservative fallback: size from height, bottom edge as baseline.
            words.push(Word {
                text: entry["text"].as_str().context("word text")?.to_owned(),
                rect,
                style: WordStyle {
                    font_size: rect.height(),
                    baseline_y: rect.y1,
                    ..WordStyle::default()
                },
            });
        }
        Ok(words)
    }

    pub fn image_rects(&self) -> Result<Vec<ImageRect>> {
        let text = s2e_images(self.handle, self.index);
        let value: serde_json::Value = serde_json::from_str(&text).context("reading images")?;
        let mut rects = Vec::new();
        for entry in value.as_array().context("images are not a list")? {
            rects.push(ImageRect {
                rect: rect_from(&entry["rect"])?,
                width_px: entry["width_px"].as_u64().unwrap_or(0) as u32,
                height_px: entry["height_px"].as_u64().unwrap_or(0) as u32,
            });
        }
        Ok(rects)
    }

    pub fn drawing_groups(&self) -> Result<Vec<DrawingGroup>> {
        let text = s2e_drawings(self.handle, self.index);
        let value: serde_json::Value = serde_json::from_str(&text).context("reading drawings")?;
        let mut groups = Vec::new();
        for entry in value.as_array().context("drawings are not a list")? {
            groups.push(DrawingGroup {
                rect: rect_from(&entry["rect"])?,
                items: entry["items"].as_u64().unwrap_or(0) as usize,
                filled: entry["filled"].as_bool().unwrap_or(false),
                stroked: entry["stroked"].as_bool().unwrap_or(false),
            });
        }
        Ok(groups)
    }

    pub fn pixmap(&self, matrix: [f32; 6]) -> Result<Gray8> {
        let rendered = self.render(matrix, true)?;
        Ok(Gray8 {
            width: rendered.width,
            height: rendered.height,
            data: rendered.gray,
        })
    }

    pub fn pixmap_color(&self, matrix: [f32; 6]) -> Result<Rgb8> {
        let rendered = self.render(matrix, false)?;
        Ok(Rgb8 {
            width: rendered.width,
            height: rendered.height,
            data: rendered.rgb,
        })
    }

    /// Renders `matrix` and keeps only the top-left `width` x `height` pixels,
    /// which is where a translated region lands. Mirrors `native.rs`.
    pub fn pixmap_region(&self, matrix: [f32; 6], width: u32, height: u32) -> Result<Gray8> {
        let rendered = self.render(matrix, true)?;
        let (left, top, width, height) =
            region_window(rendered.width, rendered.height, rendered.x, rendered.y, width, height)?;
        let stride = rendered.width as usize;
        let mut data = Vec::with_capacity(width as usize * height as usize);
        for row in 0..height as usize {
            let start = (top as usize + row) * stride + left as usize;
            data.extend_from_slice(&rendered.gray[start..start + width as usize]);
        }
        Ok(Gray8 {
            width,
            height,
            data,
        })
    }

    pub fn pixmap_region_color(&self, matrix: [f32; 6], width: u32, height: u32) -> Result<Rgb8> {
        let rendered = self.render(matrix, false)?;
        let (left, top, width, height) =
            region_window(rendered.width, rendered.height, rendered.x, rendered.y, width, height)?;
        let stride = rendered.width as usize * 3;
        let mut data = Vec::with_capacity(width as usize * 3 * height as usize);
        for row in 0..height as usize {
            let start = (top as usize + row) * stride + left as usize * 3;
            data.extend_from_slice(&rendered.rgb[start..start + width as usize * 3]);
        }
        Ok(Rgb8 {
            width,
            height,
            data,
        })
    }

    pub fn image_dpi(&self) -> Result<Option<f32>> {
        let (max_width, _) = self.image_extent()?;
        if max_width <= 0.0 {
            return Ok(None);
        }
        Ok(Some(max_width * 72.0 / self.width.max(1.0)))
    }

    pub fn image_cover(&self) -> Result<f32> {
        let (max_width, max_height) = self.image_extent()?;
        let page_area = (self.width * self.height).max(1.0);
        Ok(((max_width * max_height) / page_area).min(1.0))
    }

    fn image_extent(&self) -> Result<(f32, f32)> {
        let text = s2e_image_extent(self.handle, self.index);
        let value: serde_json::Value = serde_json::from_str(&text).context("reading images")?;
        Ok((
            value["max_width"].as_f64().unwrap_or(0.0) as f32,
            value["max_height"].as_f64().unwrap_or(0.0) as f32,
        ))
    }

    fn render(&self, matrix: [f32; 6], gray: bool) -> Result<Rendered> {
        let array = s2e_render(self.handle, self.index, &matrix, gray);
        let number = |index: u32| -> Result<f32> {
            array
                .get(index)
                .as_f64()
                .map(|value| value as f32)
                .ok_or_else(|| anyhow!("render metadata is missing"))
        };
        let width = number(0)? as u32;
        let height = number(1)? as u32;
        let x = number(2)?;
        let y = number(3)?;
        let data = Uint8Array::new(&array.get(4)).to_vec();
        let expected = width as usize * height as usize * if gray { 1 } else { 3 };
        if data.len() != expected {
            bail!(
                "render returned {} bytes for {}x{} ({} expected)",
                data.len(),
                width,
                height,
                expected
            );
        }
        if gray {
            Ok(Rendered {
                width,
                height,
                x,
                y,
                gray: data,
                rgb: Vec::new(),
            })
        } else {
            Ok(Rendered {
                width,
                height,
                x,
                y,
                gray: Vec::new(),
                rgb: data,
            })
        }
    }
}

struct Rendered {
    width: u32,
    height: u32,
    x: f32,
    y: f32,
    gray: Vec<u8>,
    rgb: Vec<u8>,
}

fn rect_from(value: &serde_json::Value) -> Result<Rect> {
    let numbers = value.as_array().context("rect")?;
    let at = |index: usize| -> Result<f32> {
        numbers
            .get(index)
            .and_then(|number| number.as_f64())
            .map(|number| number as f32)
            .context("rect corner")
    };
    Ok(Rect::new(at(0)?, at(1)?, at(2)?, at(3)?))
}

/// Where a translated region lands in the rendered page, clipped to it.
/// Mirrors `native.rs` including the error message.
fn region_window(
    page_width: u32,
    page_height: u32,
    origin_x: f32,
    origin_y: f32,
    width: u32,
    height: u32,
) -> Result<(u32, u32, u32, u32)> {
    let left = (-origin_x).max(0.0) as u32;
    let top = (-origin_y).max(0.0) as u32;

    if left >= page_width || top >= page_height || width == 0 || height == 0 {
        bail!(
            "crop starts outside the rendered page (origin {origin_x},{origin_y}, page {page_width}x{page_height})"
        );
    }

    Ok((
        left,
        top,
        width.min(page_width - left),
        height.min(page_height - top),
    ))
}
