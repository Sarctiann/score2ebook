//! Column bands: one or two vertical strips of ink, never merged across the
//! gutter.

use crate::model::Rect;
use crate::raster::Raster;

/// Running headers and page numbers live in the outer 8 %.
const IGNORED_BAND: f32 = 0.08;
/// A gutter must be at least this wide, in PDF points.
const MIN_GUTTER_PT: f32 = 8.0;
/// Each band must be at least this fraction of the page width.
const MIN_BAND: f32 = 0.30;
/// Gutters are only looked for inside this horizontal window.
const GUTTER_WINDOW: (f32, f32) = (0.10, 0.90);

/// Rows whose longest dark run spans this much of the page are rules, staffs or
/// full-width figures: they say nothing about the column layout.
const FULL_WIDTH_RUN: f32 = 0.80;

pub fn detect_columns(raster: &Raster, page_size: (f32, f32)) -> Vec<Rect> {
    let (page_width, page_height) = page_size;
    let band = Rect::new(
        0.0,
        page_height * IGNORED_BAND,
        page_width,
        page_height * (1.0 - IGNORED_BAND),
    );

    let profile = text_profile(raster, band, page_width);
    // A page of nothing but rules has no text rows; fall back to raw ink.
    let profile = if profile.iter().all(|&count| count == 0) {
        raster.ink_columns(band)
    } else {
        profile
    };
    if profile.is_empty() {
        return Vec::new();
    }

    let (first, last) = match (
        profile.iter().position(|&c| c > 0),
        profile.iter().rposition(|&c| c > 0),
    ) {
        (Some(first), Some(last)) => (first, last + 1),
        _ => return Vec::new(),
    };

    let to_points = |px: usize| px as f32 / raster.scale;

    if let Some((gutter_start, gutter_end)) =
        widest_gutter(&profile, first, last, raster, page_width)
    {
        let left_width = to_points(gutter_start) - to_points(first);
        let right_width = to_points(last) - to_points(gutter_end);

        if left_width >= page_width * MIN_BAND && right_width >= page_width * MIN_BAND {
            return vec![
                Rect::new(to_points(first), 0.0, to_points(gutter_start), page_height),
                Rect::new(to_points(gutter_end), 0.0, to_points(last), page_height),
            ];
        }
    }

    vec![Rect::new(
        to_points(first),
        0.0,
        to_points(last),
        page_height,
    )]
}

/// Ink per column, ignoring rows that belong to a rule, a staff or a
/// full-width figure. Without this a single full-width element erases the
/// gutter and two-column prose is read in interleaved rows.
fn text_profile(raster: &Raster, band: Rect, page_width: f32) -> Vec<u32> {
    let (x0, y0, x1, y1) = raster.pixel_bounds(band);
    let mut profile = vec![0u32; (x1 - x0) as usize];
    let full_width = page_width * raster.scale * FULL_WIDTH_RUN;

    for y in y0..y1 {
        let mut run = 0u32;
        let mut longest = 0u32;
        for x in x0..x1 {
            if raster.is_ink(x, y) {
                run += 1;
                longest = longest.max(run);
            } else {
                run = 0;
            }
        }

        if longest as f32 >= full_width {
            continue;
        }

        for x in x0..x1 {
            if raster.is_ink(x, y) {
                profile[(x - x0) as usize] += 1;
            }
        }
    }

    profile
}

/// Widest run of empty columns between `first` and `last` whose centre sits
/// inside the gutter window. Indices are absolute page pixels.
fn widest_gutter(
    profile: &[u32],
    first: usize,
    last: usize,
    raster: &Raster,
    page_width: f32,
) -> Option<(usize, usize)> {
    let min_width_px = (MIN_GUTTER_PT * raster.scale).ceil() as usize;
    let window = (
        page_width * GUTTER_WINDOW.0 * raster.scale,
        page_width * GUTTER_WINDOW.1 * raster.scale,
    );

    let mut best: Option<(usize, usize)> = None;
    let mut start: Option<usize> = None;

    for (index, &value) in profile.iter().enumerate().take(last).skip(first) {
        match (value, start) {
            (0, None) => start = Some(index),
            (0, Some(_)) => {}
            (_, Some(begin)) => {
                let centre = (begin + index) as f32 / 2.0;
                let inside = centre >= window.0 && centre <= window.1;
                if index - begin >= min_width_px
                    && inside
                    && best.is_none_or(|(b0, b1)| index - begin > b1 - b0)
                {
                    best = Some((begin, index));
                }
                start = None;
            }
            (_, None) => {}
        }
    }

    if let Some(begin) = start {
        let centre = (begin + last) as f32 / 2.0;
        if last - begin >= min_width_px
            && centre >= window.0
            && centre <= window.1
            && best.is_none_or(|(b0, b1)| last - begin > b1 - b0)
        {
            best = Some((begin, last));
        }
    }

    best
}
