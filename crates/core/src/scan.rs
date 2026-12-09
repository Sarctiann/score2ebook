//! Geometry for scanned pages: skew, deskewed canvas and margins.

use anyhow::Result;

use crate::model::Rect;
use crate::pdf::{PdfDoc, Rgb8};
use crate::raster::{Raster, SCAN_INK_THRESHOLD};
use crate::render::{compose, rotate, scale_matrix, translate};

/// Coarse sweep of the skew search, in degrees.
const COARSE_RANGE: f32 = 10.0;
const COARSE_STEP: f32 = 0.5;
/// Refinement around the coarse best, in degrees.
const FINE_RANGE: f32 = 0.5;
const FINE_STEP: f32 = 0.02;
/// Below this many ink samples the estimate is noise.
const MIN_SAMPLES: usize = 50;

/// Returns the rotation to apply to make the page's lines horizontal, in
/// degrees. A page whose content descends to the right returns a negative
/// angle. Zero when the page is straight or too empty to judge.
pub fn estimate_skew(raster: &Raster) -> f32 {
    let mut points: Vec<(f32, f32)> = Vec::new();
    for y in (0..raster.height).step_by(2) {
        for x in (0..raster.width).step_by(2) {
            if raster.is_ink(x, y) {
                points.push((x as f32, y as f32));
            }
        }
    }
    if points.len() < MIN_SAMPLES {
        return 0.0;
    }

    // A fixed bin range across angles keeps the variances comparable.
    let max_shift = raster.width as f32 * COARSE_RANGE.to_radians().tan() + 2.0;
    let min = -max_shift;
    let max = raster.height as f32 + max_shift;
    let bins_len = (max - min).ceil().max(1.0) as usize;

    let (coarse, best_score, worst_score, _) = sweep(
        &points,
        -COARSE_RANGE,
        COARSE_RANGE,
        COARSE_STEP,
        min,
        bins_len,
    );
    if best_score <= worst_score * 1.1 {
        return 0.0;
    }

    let (fine, _, _, _) = sweep(
        &points,
        coarse - FINE_RANGE,
        coarse + FINE_RANGE,
        FINE_STEP,
        min,
        bins_len,
    );
    -fine
}

/// Angle of a figure's frame, measured from the ink inside `rect`. The frame's
/// long borders (or the staff inside) give a strong projection peak; a region
/// with no long horizontal structure returns 0.
pub fn frame_angle(raster: &Raster, rect: Rect) -> f32 {
    let (x0, y0, x1, y1) = raster.pixel_bounds(rect);
    if x1 <= x0 || y1 <= y0 {
        return 0.0;
    }

    let mut points: Vec<(f32, f32)> = Vec::new();
    for y in (y0..y1).step_by(2) {
        for x in (x0..x1).step_by(2) {
            if raster.is_ink(x, y) {
                points.push((x as f32, y as f32));
            }
        }
    }
    if points.len() < MIN_SAMPLES {
        return 0.0;
    }

    let width = (x1 - x0) as f32;
    let max_shift = width * COARSE_RANGE.to_radians().tan() + 2.0;
    let min = -max_shift;
    let max = (y1 - y0) as f32 + max_shift;
    let bins_len = (max - min).ceil().max(1.0) as usize;

    let (coarse, best_score, worst_score, peak) = sweep(
        &points,
        -COARSE_RANGE,
        COARSE_RANGE,
        COARSE_STEP,
        min,
        bins_len,
    );
    // A frame line must own a fifth of the sampled ink; erratic edges do not.
    if best_score <= worst_score * 1.1 || (peak as usize) * 5 < points.len() {
        return 0.0;
    }

    let (fine, _, _, _) = sweep(
        &points,
        coarse - FINE_RANGE,
        coarse + FINE_RANGE,
        FINE_STEP,
        min,
        bins_len,
    );
    -fine
}

/// Variance of the projection over an angle range, onto fixed bins. Returns
/// `(best angle, best score, worst score, biggest bin at the best angle)`.
fn sweep(
    points: &[(f32, f32)],
    from: f32,
    to: f32,
    step: f32,
    min: f32,
    bins_len: usize,
) -> (f32, f32, f32, u32) {
    let mut best_angle = from;
    let mut best_score = f32::MIN;
    let mut worst_score = f32::MAX;
    let mut peak = 0u32;

    let mut angle = from;
    while angle <= to + f32::EPSILON {
        let slope = angle.to_radians().tan();
        let mut bins = vec![0u32; bins_len];
        for (x, y) in points {
            let projected = y - x * slope;
            let bin = ((projected - min) as usize).min(bins_len - 1);
            bins[bin] += 1;
        }

        let count = bins_len as f64;
        let sum: f64 = bins.iter().map(|&value| value as f64).sum();
        let sum_sq: f64 = bins
            .iter()
            .map(|&value| (value as f64) * (value as f64))
            .sum();
        let mean = sum / count;
        let score = (sum_sq / count - mean * mean) as f32;

        let high = bins.iter().copied().max().unwrap_or(0);
        if score > best_score {
            best_score = score;
            best_angle = angle;
            peak = high;
        }
        worst_score = worst_score.min(score);
        angle += step;
    }

    (best_angle, best_score, worst_score, peak)
}

/// Size of the axis-aligned box that contains a `size` page rotated by
/// `degrees`.
pub fn rotated_size(size: (f32, f32), degrees: f32) -> (f32, f32) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    (
        size.0 * cos.abs() + size.1 * sin.abs(),
        size.0 * sin.abs() + size.1 * cos.abs(),
    )
}

/// Renders the whole page at `dpi`, rotated by `skew_deg` around its centre.
/// The returned raster is the coordinate system for detection, OCR and crops.
pub fn deskewed_raster(pdf: &PdfDoc, page: usize, dpi: f32, skew_deg: f32) -> Result<Raster> {
    let doc_page = pdf.page(page)?;
    let (width_pt, height_pt) = doc_page.size();
    let (rotated_w, rotated_h) = rotated_size((width_pt, height_pt), skew_deg);
    let scale = dpi / 72.0;
    let width_px = (rotated_w * scale).ceil().max(1.0) as u32;
    let height_px = (rotated_h * scale).ceil().max(1.0) as u32;

    let centre = (width_pt / 2.0, height_pt / 2.0);
    let mut matrix = translate(0.0, 0.0);
    matrix = compose(matrix, translate(centre.0, centre.1));
    matrix = compose(matrix, rotate(skew_deg));
    matrix = compose(matrix, translate(-centre.0, -centre.1));
    matrix = compose(matrix, scale_matrix(scale));

    let image = doc_page.pixmap_region(matrix, width_px, height_px)?;
    Ok(Raster {
        width: image.width,
        height: image.height,
        data: image.data,
        dpi,
        scale,
        ink_threshold: SCAN_INK_THRESHOLD,
    })
}

/// Colour version of `deskewed_raster`: the same geometry, three channels, so a
/// colour scan keeps its colour in the colour output modes.
pub fn deskewed_raster_color(pdf: &PdfDoc, page: usize, dpi: f32, skew_deg: f32) -> Result<Rgb8> {
    let doc_page = pdf.page(page)?;
    let (width_pt, height_pt) = doc_page.size();
    let (rotated_w, rotated_h) = rotated_size((width_pt, height_pt), skew_deg);
    let scale = dpi / 72.0;
    let width_px = (rotated_w * scale).ceil().max(1.0) as u32;
    let height_px = (rotated_h * scale).ceil().max(1.0) as u32;

    let centre = (width_pt / 2.0, height_pt / 2.0);
    let mut matrix = translate(0.0, 0.0);
    matrix = compose(matrix, translate(centre.0, centre.1));
    matrix = compose(matrix, rotate(skew_deg));
    matrix = compose(matrix, translate(-centre.0, -centre.1));
    matrix = compose(matrix, scale_matrix(scale));

    doc_page.pixmap_region_color(matrix, width_px, height_px)
}

/// Paints the outer margins white: spiral holes and page numbers live there.
pub fn mask_margins(raster: &mut Raster) {
    // The scans bind on the left. Keep the mask tight: at 5% it erased the
    // system brace, which sits a few points inside the margin.
    let mask_left = (raster.width as f32 * 0.02) as u32;
    let mask_right = (raster.width as f32 * 0.02) as u32;
    let mask_y = (raster.height as f32 * 0.03) as u32;
    let width = raster.width as usize;

    for y in 0..mask_y.min(raster.height) {
        let start = y as usize * width;
        raster.data[start..start + width].fill(255);
    }
    for y in raster.height.saturating_sub(mask_y)..raster.height {
        let start = y as usize * width;
        raster.data[start..start + width].fill(255);
    }
    for y in mask_y..raster.height.saturating_sub(mask_y) {
        let start = y as usize * width;
        let left = mask_left.min(raster.width) as usize;
        let right = mask_right.min(raster.width) as usize;
        raster.data[start..start + left].fill(255);
        raster.data[start + width - right..start + width].fill(255);
    }
}

/// Native dpi of the scan, clamped to a sane range; 200 when the page has no
/// image.
pub fn image_dpi(pdf: &PdfDoc, page: usize) -> Result<f32> {
    Ok(pdf
        .image_dpi(page)?
        .map_or(200.0, |dpi| dpi.clamp(120.0, 400.0)))
}
