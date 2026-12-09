//! Staff line detection and per-staff skew.
//!
//! Phase 1 targets born-digital pages, where staves are straight. A raster row
//! cut through a skewed staff only touches one line, so run-length plus
//! x-overlap cannot group five lines; real deskew belongs to Phase 2, before
//! detection. `staff_angle` still measures the small residual skew that
//! `render_region` undoes.

use crate::model::{Rect, Staff};
use crate::raster::Raster;

/// Staff spacing accepted by the detector, in raster pixels.
const STAFF_GAP_PX: (f32, f32) = (8.0, 32.0);
/// Gap tolerance around the group's mean spacing.
const GAP_TOLERANCE: f32 = 0.25;
/// Relaxed pass for fragments: minimum run as a fraction of the column width.
const FRAGMENT_RUN: f32 = 0.15;
const FRAGMENT_OVERLAP: f32 = 0.95;
const FRAGMENT_MIN_X: f32 = 0.10;
/// A fragment narrower than this fraction of its column is a fragment.
const MIN_WIDTH_FRACTION: f32 = 0.60;
/// Least-squares residual above this (raster px) means the "line" was noise.
const MAX_FIT_ERROR_PX: f32 = 1.2;

pub fn binarize(raster: &Raster) -> Vec<bool> {
    raster
        .data
        .iter()
        .map(|&pixel| pixel < raster.ink_threshold)
        .collect()
}

pub fn find_staves(raster: &Raster, column: Rect) -> Vec<Staff> {
    find_staves_with_band(raster, column, 1)
}

/// Same detector, but each row looks `band` rows down for ink. Scans need a
/// band of 2: their lines wander by a pixel, and a single row breaks the run.
pub fn find_staves_with_band(raster: &Raster, column: Rect, band: u32) -> Vec<Staff> {
    // Scanned lines break on faint segments and small folds. Try the strict
    // run first; when it finds nothing in the column, retry at the fragment
    // fraction, where five aligned rows are still unmistakably a staff.
    let strict_run = if band > 1 { 0.30 } else { 0.50 };
    let mut staves = detect(raster, column, strict_run, 0.80, 0.0, band);
    if staves.is_empty() && band > 1 {
        staves = detect(raster, column, FRAGMENT_RUN, 0.80, 0.0, band);
    }

    // Fragments (pickups) live in the same column as ordinary staves, so this
    // pass always runs; results already found by the strict pass are dropped,
    // and so is anything wide or stacked enough to be a false positive.
    for fragment in detect(
        raster,
        column,
        FRAGMENT_RUN,
        FRAGMENT_OVERLAP,
        FRAGMENT_MIN_X,
        band,
    ) {
        let width = fragment.x1 - fragment.x0;
        if width >= column.width() * MIN_WIDTH_FRACTION {
            continue;
        }
        if staves.iter().any(|existing| {
            same_staff(existing, &fragment) || vertical_overlap_pt(existing, &fragment) > 0.0
        }) {
            continue;
        }
        staves.push(fragment);
    }

    staves.sort_by(|a, b| {
        a.ys[0]
            .partial_cmp(&b.ys[0])
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    staves
}

fn vertical_overlap_pt(a: &Staff, b: &Staff) -> f32 {
    a.ys[4].min(b.ys[4]) - a.ys[0].max(b.ys[0])
}

/// Same five lines, found by both passes with slightly different x bounds.
fn same_staff(a: &Staff, b: &Staff) -> bool {
    let centre_gap = (a.ys[2] - b.ys[2]).abs();
    let spacing = (a.ys[4] - a.ys[0]).max(1.0);
    let overlap = a.x1.min(b.x1) - a.x0.max(b.x0);
    centre_gap < spacing * 0.5 && overlap > 0.0
}

/// Average angle of the staff's middle line, in degrees, positive when the
/// staff rises to the right (y decreases as x grows).
pub fn staff_angle(raster: &Raster, staff: &Staff) -> f32 {
    let middle = staff.ys[2];
    let band = Rect::new(
        staff.x0,
        middle - STAFF_GAP_PX.1 / raster.scale,
        staff.x1,
        middle + STAFF_GAP_PX.1 / raster.scale,
    );
    let (x0, y0, x1, y1) = raster.pixel_bounds(band);
    if x1 <= x0 || y1 <= y0 {
        return 0.0;
    }

    let mut expected = ((middle * raster.scale) - y0 as f32).clamp(0.0, (y1 - y0) as f32);
    let mut samples: Vec<(f32, f32)> = Vec::new();

    let mut x = x0;
    while x < x1 {
        let centre = expected.round() as i32;
        let mut darkest: Option<(u8, i32)> = None;
        for dy in -6_i32..=6 {
            let y = centre + dy;
            if y < 0 || y >= (y1 - y0) as i32 {
                continue;
            }
            let value = raster.data[((y0 + y as u32) * raster.width + x) as usize];
            if value < raster.ink_threshold && darkest.is_none_or(|(best, _)| value < best) {
                darkest = Some((value, y));
            }
        }
        if let Some((_, y)) = darkest {
            samples.push((x as f32, y as f32));
            expected = y as f32;
        }
        x += 4;
    }

    if samples.len() < 2 {
        return 0.0;
    }

    let n = samples.len() as f32;
    let mean_x = samples.iter().map(|(x, _)| *x).sum::<f32>() / n;
    let mean_y = samples.iter().map(|(_, y)| *y).sum::<f32>() / n;
    let mut numerator = 0.0;
    let mut denominator = 0.0;
    for (x, y) in &samples {
        numerator += (x - mean_x) * (y - mean_y);
        denominator += (x - mean_x) * (x - mean_x);
    }
    if denominator == 0.0 {
        return 0.0;
    }

    let slope = numerator / denominator;
    let intercept = mean_y - slope * mean_x;

    // Reject a poor fit: tracking can wander onto noteheads and glyphs, and a
    // bogus angle would rotate a crop that was perfectly straight.
    let mut squared_error = 0.0;
    for (x, y) in &samples {
        let predicted = slope * x + intercept;
        squared_error += (y - predicted) * (y - predicted);
    }
    let rmse = (squared_error / n).sqrt();
    if rmse > MAX_FIT_ERROR_PX {
        return 0.0;
    }

    // y grows downward, so a staff that rises to the right has a negative slope.
    -slope.atan().to_degrees()
}

#[derive(Debug, Clone, Copy)]
struct LineRow {
    /// First and last row index of this line, included.
    y_first: u32,
    y_last: u32,
    x0: u32,
    x1: u32,
}

impl LineRow {
    fn y(&self) -> f32 {
        (self.y_first + self.y_last) as f32 / 2.0
    }
}

fn detect(
    raster: &Raster,
    column: Rect,
    min_run_fraction: f32,
    min_overlap: f32,
    min_x_fraction: f32,
    band: u32,
) -> Vec<Staff> {
    let (x0, y0, x1, y1) = raster.pixel_bounds(column);
    if x1 <= x0 || y1 <= y0 {
        return Vec::new();
    }
    let column_width = (x1 - x0) as f32;
    let min_run = (column_width * min_run_fraction).max(1.0) as u32;

    let rows = line_rows(raster, x0, x1, y0, y1, min_run, band);
    let lines = merge_rows(rows);

    let mut staves = Vec::new();
    let mut index = 0;
    while index + 5 <= lines.len() {
        let group = &lines[index..index + 5];
        if is_staff(group, min_overlap, min_x_fraction, column_width) {
            staves.push(to_staff(group, raster));
            index += 5;
        } else {
            index += 1;
        }
    }
    staves
}

fn line_rows(
    raster: &Raster,
    x0: u32,
    x1: u32,
    y0: u32,
    y1: u32,
    min_run: u32,
    band: u32,
) -> Vec<LineRow> {
    let band = band.max(1);
    // Scans leave one- or two-pixel holes where the line fades; join across
    // them so a broken line still counts as one run.
    let max_gap = if band > 1 { 2 } else { 0 };
    let mut rows = Vec::new();
    for y in y0..y1 {
        let mut best: (u32, u32) = (0, 0);
        let mut run_start: Option<u32> = None;
        for x in x0..x1 {
            let ink = |dx: u32| {
                x + dx < x1 && (0..band).any(|dy| y + dy < y1 && raster.is_ink(x + dx, y + dy))
            };
            let ink = ink(0) || (1..=max_gap).any(ink);
            if ink {
                run_start.get_or_insert(x);
            } else if let Some(start) = run_start.take() {
                if x - start > best.0 {
                    best = (x - start, start);
                }
            }
        }
        if let Some(start) = run_start {
            if x1 - start > best.0 {
                best = (x1 - start, start);
            }
        }
        if best.0 >= min_run {
            rows.push(LineRow {
                y_first: y,
                y_last: y,
                x0: best.1,
                x1: best.1 + best.0,
            });
        }
    }
    rows
}

fn merge_rows(rows: Vec<LineRow>) -> Vec<LineRow> {
    let mut merged: Vec<LineRow> = Vec::new();
    for row in rows {
        match merged.last_mut() {
            Some(last) if row.y_first <= last.y_last + 1 => {
                last.y_last = row.y_last;
                last.x0 = last.x0.min(row.x0);
                last.x1 = last.x1.max(row.x1);
            }
            _ => merged.push(row),
        }
    }
    merged
}

fn is_staff(group: &[LineRow], min_overlap: f32, min_x_fraction: f32, column_width: f32) -> bool {
    let ys: Vec<f32> = group.iter().map(LineRow::y).collect();
    let gaps: Vec<f32> = ys.windows(2).map(|w| w[1] - w[0]).collect();
    let mean = gaps.iter().sum::<f32>() / gaps.len() as f32;
    if mean < STAFF_GAP_PX.0 || mean > STAFF_GAP_PX.1 {
        return false;
    }
    if !gaps
        .iter()
        .all(|gap| (gap - mean).abs() <= mean * GAP_TOLERANCE)
    {
        return false;
    }

    let overlap_x0 = group.iter().map(|line| line.x0).max().unwrap_or(0);
    let overlap_x1 = group.iter().map(|line| line.x1).min().unwrap_or(0);
    let shortest = group
        .iter()
        .map(|line| line.x1 - line.x0)
        .min()
        .unwrap_or(0) as f32;
    if shortest == 0.0 {
        return false;
    }
    let overlap = if overlap_x1 > overlap_x0 {
        (overlap_x1 - overlap_x0) as f32
    } else {
        0.0
    };
    if overlap / shortest < min_overlap {
        return false;
    }

    let span = (group.iter().map(|line| line.x1).max().unwrap_or(0)
        - group.iter().map(|line| line.x0).min().unwrap_or(0)) as f32;
    if span / column_width < min_x_fraction {
        return false;
    }

    true
}

fn to_staff(group: &[LineRow], raster: &Raster) -> Staff {
    let mut ys = [0.0_f32; 5];
    for (slot, line) in ys.iter_mut().zip(group) {
        *slot = line.y() / raster.scale;
    }
    Staff {
        ys,
        x0: group.iter().map(|line| line.x0).min().unwrap_or(0) as f32 / raster.scale,
        x1: group.iter().map(|line| line.x1).max().unwrap_or(0) as f32 / raster.scale,
    }
}
