//! Rendering a region to an 8-bit grayscale crop.

use anyhow::{Context, Result};
use image::{GrayImage, ImageFormat, RgbImage};

use crate::model::Rect;
use crate::pdf::{Gray8, PdfDoc, Rgb8};

/// No upscaling beyond this factor on top of native.
const MAX_UPSCALE: f32 = 2.0;

/// Kaleido 3 panels wash colours out; pre-boost saturation around luminance and
/// add a little contrast. Neutral greys stay neutral.
const KALEIDO_SATURATION: f32 = 1.40;
const KALEIDO_CONTRAST: f32 = 1.08;

/// A rendered crop or figure, before it becomes a PNG.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Image {
    Gray(Gray8),
    Rgb(Rgb8),
}

impl Image {
    pub fn width(&self) -> u32 {
        match self {
            Image::Gray(image) => image.width,
            Image::Rgb(image) => image.width,
        }
    }

    pub fn height(&self) -> u32 {
        match self {
            Image::Gray(image) => image.height,
            Image::Rgb(image) => image.height,
        }
    }

    pub fn encode_png(&self) -> Result<Vec<u8>> {
        match self {
            Image::Gray(image) => encode_png(image),
            Image::Rgb(image) => encode_png_rgb(image),
        }
    }
}

pub fn render_region(
    pdf: &PdfDoc,
    page: usize,
    rect: Rect,
    angle_deg: f32,
    target_width_px: u32,
    native_dpi: f32,
) -> Result<Gray8> {
    let (matrix, width_px, height_px) =
        region_geometry(rect, angle_deg, target_width_px, native_dpi);
    pdf.page(page)?.pixmap_region(matrix, width_px, height_px)
}

/// Colour version of `render_region`.
pub fn render_region_color(
    pdf: &PdfDoc,
    page: usize,
    rect: Rect,
    angle_deg: f32,
    target_width_px: u32,
    native_dpi: f32,
) -> Result<Rgb8> {
    let (matrix, width_px, height_px) =
        region_geometry(rect, angle_deg, target_width_px, native_dpi);
    pdf.page(page)?
        .pixmap_region_color(matrix, width_px, height_px)
}

/// Matrix and pixel size for one region, shared by the gray and colour renders.
fn region_geometry(
    rect: Rect,
    angle_deg: f32,
    target_width_px: u32,
    native_dpi: f32,
) -> (Matrix, u32, u32) {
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
    (matrix, width_px, height_px)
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

    let target = crop_target(rect, target_width_px, native_dpi);

    if target == width {
        return Ok(Gray8 {
            width,
            height,
            data,
        });
    }

    let image = GrayImage::from_raw(width, height, data)
        .context("crop dimensions do not match its pixel data")?;
    let resized_height = (height as f32 * target as f32 / width as f32)
        .round()
        .max(1.0) as u32;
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

/// Colour version of `crop_from_page`.
pub fn crop_from_page_color(
    page: &Rgb8,
    scale: f32,
    rect: Rect,
    target_width_px: u32,
    native_dpi: f32,
) -> Result<Rgb8> {
    let x0 = (rect.x0 * scale).floor().max(0.0) as u32;
    let y0 = (rect.y0 * scale).floor().max(0.0) as u32;
    let x1 = (rect.x1 * scale).ceil().min(page.width as f32) as u32;
    let y1 = (rect.y1 * scale).ceil().min(page.height as f32) as u32;

    if x1 <= x0 || y1 <= y0 {
        anyhow::bail!("region {:?} is outside the page raster", rect);
    }

    let width = x1 - x0;
    let height = y1 - y0;
    let mut data = Vec::with_capacity(width as usize * height as usize * 3);
    for row in 0..height {
        let start = (((y0 + row) * page.width + x0) * 3) as usize;
        data.extend_from_slice(&page.data[start..start + width as usize * 3]);
    }

    let target = crop_target(rect, target_width_px, native_dpi);

    if target == width {
        return Ok(Rgb8 {
            width,
            height,
            data,
        });
    }

    let image = RgbImage::from_raw(width, height, data)
        .context("crop dimensions do not match its pixel data")?;
    let resized_height = (height as f32 * target as f32 / width as f32)
        .round()
        .max(1.0) as u32;
    let resized = image::imageops::resize(
        &image,
        target,
        resized_height,
        image::imageops::FilterType::Lanczos3,
    );

    Ok(Rgb8 {
        width: resized.width(),
        height: resized.height(),
        data: resized.into_raw(),
    })
}

fn crop_target(rect: Rect, target_width_px: u32, native_dpi: f32) -> u32 {
    let native_width = rect.width() * native_dpi / 72.0;
    (target_width_px as f32)
        .min(native_width * MAX_UPSCALE)
        .max(1.0)
        .round() as u32
}

/// Crops a region from a page rasterised once, sampling through a rotation
/// about the region centre. Samples that fall outside the uncropped region are
/// white, so a neighbour's ink cannot appear in the corners.
pub fn crop_rotated_from_page(
    page: &Gray8,
    scale: f32,
    rect: Rect,
    angle_deg: f32,
    target_width_px: u32,
    native_dpi: f32,
) -> Result<Gray8> {
    let width = crop_target(rect, target_width_px, native_dpi);
    let height = rotated_crop_height(rect, width);
    let (sin, cos) = (-angle_deg).to_radians().sin_cos();
    let (cx, cy) = rect.centre();
    let mut data = vec![255u8; width as usize * height as usize];

    for oy in 0..height {
        for ox in 0..width {
            let u = (ox as f32 + 0.5) / width as f32 * rect.width() - rect.width() / 2.0;
            let v = (oy as f32 + 0.5) / height as f32 * rect.height() - rect.height() / 2.0;
            let x = cx + u * cos - v * sin;
            let y = cy + u * sin + v * cos;
            if x < rect.x0 || x >= rect.x1 || y < rect.y0 || y >= rect.y1 {
                continue;
            }
            if let Some(value) = sample_gray(page, x * scale - 0.5, y * scale - 0.5) {
                data[(oy * width + ox) as usize] = value;
            }
        }
    }

    Ok(Gray8 {
        width,
        height,
        data,
    })
}

/// Colour twin of `crop_rotated_from_page`.
pub fn crop_rotated_from_page_color(
    page: &Rgb8,
    scale: f32,
    rect: Rect,
    angle_deg: f32,
    target_width_px: u32,
    native_dpi: f32,
) -> Result<Rgb8> {
    let width = crop_target(rect, target_width_px, native_dpi);
    let height = rotated_crop_height(rect, width);
    let (sin, cos) = (-angle_deg).to_radians().sin_cos();
    let (cx, cy) = rect.centre();
    let mut data = vec![255u8; width as usize * height as usize * 3];

    for oy in 0..height {
        for ox in 0..width {
            let u = (ox as f32 + 0.5) / width as f32 * rect.width() - rect.width() / 2.0;
            let v = (oy as f32 + 0.5) / height as f32 * rect.height() - rect.height() / 2.0;
            let x = cx + u * cos - v * sin;
            let y = cy + u * sin + v * cos;
            if x < rect.x0 || x >= rect.x1 || y < rect.y0 || y >= rect.y1 {
                continue;
            }
            if let Some(rgb) = sample_rgb(page, x * scale - 0.5, y * scale - 0.5) {
                let at = ((oy * width + ox) * 3) as usize;
                data[at..at + 3].copy_from_slice(&rgb);
            }
        }
    }

    Ok(Rgb8 {
        width,
        height,
        data,
    })
}

fn rotated_crop_height(rect: Rect, width: u32) -> u32 {
    ((rect.height() / rect.width().max(0.01)) * width as f32)
        .round()
        .max(1.0) as u32
}

fn sample_gray(page: &Gray8, x: f32, y: f32) -> Option<u8> {
    if x < 0.0 || y < 0.0 || x > (page.width - 1) as f32 || y > (page.height - 1) as f32 {
        return None;
    }
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let x1 = (x0 + 1).min(page.width - 1);
    let y1 = (y0 + 1).min(page.height - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let at = |x: u32, y: u32| page.data[(y * page.width + x) as usize] as f32;
    let value = at(x0, y0) * (1.0 - fx) * (1.0 - fy)
        + at(x1, y0) * fx * (1.0 - fy)
        + at(x0, y1) * (1.0 - fx) * fy
        + at(x1, y1) * fx * fy;
    Some(value.clamp(0.0, 255.0) as u8)
}

fn sample_rgb(page: &Rgb8, x: f32, y: f32) -> Option<[u8; 3]> {
    if x < 0.0 || y < 0.0 || x > (page.width - 1) as f32 || y > (page.height - 1) as f32 {
        return None;
    }
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let x1 = (x0 + 1).min(page.width - 1);
    let y1 = (y0 + 1).min(page.height - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let at = |x: u32, y: u32| {
        let index = ((y * page.width + x) * 3) as usize;
        [page.data[index], page.data[index + 1], page.data[index + 2]]
    };
    let mix = |channel: usize| {
        let value = at(x0, y0)[channel] as f32 * (1.0 - fx) * (1.0 - fy)
            + at(x1, y0)[channel] as f32 * fx * (1.0 - fy)
            + at(x0, y1)[channel] as f32 * (1.0 - fx) * fy
            + at(x1, y1)[channel] as f32 * fx * fy;
        value.clamp(0.0, 255.0) as u8
    };
    Some([mix(0), mix(1), mix(2)])
}

pub fn encode_png(img: &Gray8) -> Result<Vec<u8>> {
    let buffer = GrayImage::from_raw(img.width, img.height, img.data.clone())
        .context("crop dimensions do not match its pixel data")?;
    let mut out = Vec::new();
    buffer.write_to(&mut std::io::Cursor::new(&mut out), ImageFormat::Png)?;
    Ok(out)
}

pub fn encode_png_rgb(img: &Rgb8) -> Result<Vec<u8>> {
    let buffer = RgbImage::from_raw(img.width, img.height, img.data.clone())
        .context("crop dimensions do not match its pixel data")?;
    let mut out = Vec::new();
    buffer.write_to(&mut std::io::Cursor::new(&mut out), ImageFormat::Png)?;
    Ok(out)
}

/// Boosts saturation around luminance and adds a mild contrast, so a colour
/// e-ink panel shows something closer to the source. Greys stay grey.
pub fn apply_kaleido(image: &mut Rgb8) {
    for pixel in image.data.chunks_exact_mut(3) {
        let r = pixel[0] as f32;
        let g = pixel[1] as f32;
        let b = pixel[2] as f32;
        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        for (channel, value) in pixel.iter_mut().zip([r, g, b]) {
            let saturated = luma + (value - luma) * KALEIDO_SATURATION;
            let contrasted = (saturated - 128.0) * KALEIDO_CONTRAST + 128.0;
            *channel = contrasted.clamp(0.0, 255.0).round() as u8;
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn spread(data: &[u8]) -> u8 {
        data.iter().max().unwrap() - data.iter().min().unwrap()
    }

    #[test]
    fn kaleido_boosts_a_muted_colour() {
        let mut image = Rgb8 {
            width: 1,
            height: 1,
            data: vec![140, 120, 110],
        };
        let before = spread(&image.data);
        apply_kaleido(&mut image);
        assert!(
            spread(&image.data) > before,
            "saturation must grow: {:?}",
            image.data
        );
    }

    #[test]
    fn kaleido_keeps_neutral_grey_neutral() {
        let mut image = Rgb8 {
            width: 1,
            height: 1,
            data: vec![120, 120, 120],
        };
        apply_kaleido(&mut image);
        let channel = image.data[0];
        assert!(image.data.iter().all(|&value| value == channel));
        assert!((channel as i16 - 120).abs() <= 2);
    }
}
