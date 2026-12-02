//! Rendering a region to an 8-bit grayscale crop.

use anyhow::{Context, Result};
use image::{GrayImage, ImageFormat};

use crate::model::Rect;
use crate::pdf::{Gray8, PdfDoc};

/// No upscaling beyond this factor on top of native.
const MAX_UPSCALE: f32 = 1.5;

pub fn render_region(
    pdf: &PdfDoc,
    page: usize,
    rect: Rect,
    angle_deg: f32,
    target_width_px: u32,
    native_dpi: f32,
) -> Result<Gray8> {
    let native_width = rect.width() * native_dpi / 72.0;
    let wanted = (target_width_px as f32).min(native_width * MAX_UPSCALE);
    let scale = (wanted / rect.width()).max(0.01);

    let width_pt = rect.width();
    let height_pt = rect.height();
    let centre = (width_pt / 2.0, height_pt / 2.0);

    // Translate the region to the origin, rotate about its centre, then scale.
    let mut matrix = translate(-rect.x0, -rect.y0);
    matrix = compose(matrix, translate(centre.0, centre.1));
    matrix = compose(matrix, rotate(angle_deg));
    matrix = compose(matrix, translate(-centre.0, -centre.1));
    matrix = compose(matrix, scale_matrix(scale));

    let width_px = (width_pt * scale).round().max(1.0) as u32;
    let height_px = (height_pt * scale).round().max(1.0) as u32;

    pdf.page(page)?.pixmap_region(matrix, width_px, height_px)
}

/// Crops one region out of a page rasterised once at `scale`. Rendering the
/// page per crop is what made a 500-page book take 23 minutes; this path takes
/// one page render plus a resize.
pub fn crop_from_page(
    page: &Gray8,
    scale: f32,
    rect: Rect,
    target_width_px: u32,
    native_dpi: f32,
) -> Result<Gray8> {
    let x0 = (rect.x0 * scale).floor().max(0.0) as u32;
    let y0 = (rect.y0 * scale).floor().max(0.0) as u32;
    let x1 = (rect.x1 * scale).ceil().min(page.width as f32) as u32;
    let y1 = (rect.y1 * scale).ceil().min(page.height as f32) as u32;

    if x1 <= x0 || y1 <= y0 {
        anyhow::bail!("region {:?} is outside the page raster", rect);
    }

    let width = x1 - x0;
    let height = y1 - y0;
    let mut data = Vec::with_capacity(width as usize * height as usize);
    for row in 0..height {
        let start = ((y0 + row) * page.width + x0) as usize;
        data.extend_from_slice(&page.data[start..start + width as usize]);
    }

    let native_width = rect.width() * native_dpi / 72.0;
    let target = (target_width_px as f32)
        .min(native_width * MAX_UPSCALE)
        .max(1.0)
        .round() as u32;

    if target == width {
        return Ok(Gray8 {
            width,
            height,
            data,
        });
    }

    let image = GrayImage::from_raw(width, height, data)
        .context("crop dimensions do not match its pixel data")?;
    let resized_height = (height as f32 * target as f32 / width as f32).round().max(1.0) as u32;
    let resized = image::imageops::resize(
        &image,
        target,
        resized_height,
        image::imageops::FilterType::Lanczos3,
    );

    Ok(Gray8 {
        width: resized.width(),
        height: resized.height(),
        data: resized.into_raw(),
    })
}

pub fn encode_png(img: &Gray8) -> Result<Vec<u8>> {
    let buffer = GrayImage::from_raw(img.width, img.height, img.data.clone())
        .context("crop dimensions do not match its pixel data")?;
    let mut out = Vec::new();
    buffer.write_to(&mut std::io::Cursor::new(&mut out), ImageFormat::Png)?;
    Ok(out)
}

type Matrix = [f32; 6];

pub(crate) fn translate(tx: f32, ty: f32) -> Matrix {
    [1.0, 0.0, 0.0, 1.0, tx, ty]
}

pub(crate) fn scale_matrix(s: f32) -> Matrix {
    [s, 0.0, 0.0, s, 0.0, 0.0]
}

pub(crate) fn rotate(degrees: f32) -> Matrix {
    let (sin, cos) = degrees.to_radians().sin_cos();
    [cos, sin, -sin, cos, 0.0, 0.0]
}

/// `b ∘ a`: apply `a` first, then `b`.
pub(crate) fn compose(a: Matrix, b: Matrix) -> Matrix {
    [
        b[0] * a[0] + b[2] * a[1],
        b[1] * a[0] + b[3] * a[1],
        b[0] * a[2] + b[2] * a[3],
        b[1] * a[2] + b[3] * a[3],
        b[0] * a[4] + b[2] * a[5] + b[4],
        b[1] * a[4] + b[3] * a[5] + b[5],
    ]
}
