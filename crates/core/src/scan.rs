//! Geometry for scanned pages: skew, deskewed canvas and margins.

use crate::raster::Raster;

/// Angles tried by the skew search, in degrees.
const SKEW_RANGE: f32 = 1.0;
const SKEW_STEP: f32 = 0.1;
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
    let max_shift = raster.width as f32 * SKEW_RANGE.to_radians().tan() + 2.0;
    let min = -max_shift;
    let max = raster.height as f32 + max_shift;
    let bins_len = (max - min).ceil().max(1.0) as usize;

    let mut best_angle = 0.0;
    let mut best_score = f32::MIN;
    let mut worst_score = f32::MAX;

    let mut angle = -SKEW_RANGE;
    while angle <= SKEW_RANGE + f32::EPSILON {
        let slope = angle.to_radians().tan();
        let mut bins = vec![0u32; bins_len];
        for (x, y) in &points {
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

        if score > best_score {
            best_score = score;
            best_angle = angle;
        }
        worst_score = worst_score.min(score);
        angle += SKEW_STEP;
    }

    if best_score <= worst_score * 1.1 {
        return 0.0;
    }
    -best_angle
}
