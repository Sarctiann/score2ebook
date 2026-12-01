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

pub fn detect_columns(raster: &Raster, page_size: (f32, f32)) -> Vec<Rect> {
    let (page_width, page_height) = page_size;
    let band = Rect::new(
        0.0,
        page_height * IGNORED_BAND,
        page_width,
        page_height * (1.0 - IGNORED_BAND),
    );

    let profile = raster.ink_columns(band);
    if profile.is_empty() {
        return Vec::new();
    }

    let (first, last) = match (profile.iter().position(|&c| c > 0), profile.iter().rposition(|&c| c > 0)) {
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

    for index in first..last {
        match (profile[index], start) {
            (0, None) => start = Some(index),
            (0, Some(_)) => {}
            (_, Some(begin)) => {
                let centre = (begin + index) as f32 / 2.0;
                let inside = centre >= window.0 && centre <= window.1;
                if index - begin >= min_width_px && inside {
                    if best.is_none_or(|(b0, b1)| index - begin > b1 - b0) {
                        best = Some((begin, index));
                    }
                }
                start = None;
            }
            (_, None) => {}
        }
    }

    if let Some(begin) = start {
        let centre = (begin + last) as f32 / 2.0;
        if last - begin >= min_width_px && centre >= window.0 && centre <= window.1 {
            if best.is_none_or(|(b0, b1)| last - begin > b1 - b0) {
                best = Some((begin, last));
            }
        }
    }

    best
}
