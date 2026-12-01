//! Score regions: a system plus the notation hanging off it, never crossing into
//! prose.
//!
//! The load-bearing rule lives here: chord symbols, lyrics, dynamics and note
//! names are part of the picture, not text.

use crate::model::{Rect, Region, RegionSource, System, TextBlock};
use crate::raster::Raster;

/// Extra vertical room on each side, in staff heights.
const VERTICAL_CAP_STAFF_HEIGHTS: f32 = 1.5;
/// Pixels darker than this count as ink when trimming a crop.
const TRIM_INK_THRESHOLD: u8 = 200;
/// A caption within this distance above a region belongs to it, in PDF points.
const CAPTION_GAP_PT: f32 = 40.0;

pub fn build_regions(
    systems: &[System],
    text: &[TextBlock],
    column: Rect,
    raster: &Raster,
) -> Vec<Region> {
    let mut regions = Vec::new();

    for (index, system) in systems.iter().enumerate() {
        let cap = VERTICAL_CAP_STAFF_HEIGHTS * system_height(system);

        let y0 = vertical_bound(system.rect.y0, -cap, text, systems, index, Direction::Up);
        let y1 = vertical_bound(system.rect.y1, cap, text, systems, index, Direction::Down);

        let mut rect = Rect::new(column.x0, y0, column.x1, y1);
        grow_over_edge_labels(&mut rect, text);
        let trimmed = trim_to_ink(raster, rect, 6);

        regions.push(Region {
            id: regions.len() as u32 + 1,
            rect: Rect::new(trimmed.x0, rect.y0, trimmed.x1, rect.y1),
            system_ids: vec![index as u32],
            caption: None,
            source: RegionSource::Auto,
        });
    }

    regions
}

pub fn attach_captions(regions: &mut [Region], text: &[TextBlock]) {
    for region in regions.iter_mut() {
        if region.caption.is_some() {
            continue;
        }
        let caption = text
            .iter()
            .filter(|block| block.kind == crate::model::BlockKind::Caption)
            .filter(|block| {
                let overlap = region.rect.x1.min(block.rect.x1) - region.rect.x0.max(block.rect.x0);
                let narrower = region.rect.width().min(block.rect.width());
                narrower > 0.0 && overlap / narrower >= 0.5
            })
            .filter(|block| {
                let gap = region.rect.y0 - block.rect.y1;
                (0.0..=CAPTION_GAP_PT).contains(&gap)
            })
            .min_by(|a, b| {
                (region.rect.y0 - a.rect.y1)
                    .partial_cmp(&(region.rect.y0 - b.rect.y1))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });

        if let Some(caption) = caption {
            region.caption = Some(caption.text.trim().to_owned());
        }
    }
}

/// Interval labels ("4a justa", "trítono") sit a point or two above the staff
/// and fall just outside the vertical cap. If a block hugs an edge, the block
/// is notation: grow the region to take it whole, so `absorb` can claim it.
fn grow_over_edge_labels(rect: &mut Rect, text: &[TextBlock]) {
    /// How close a block has to sit to count as hugging.
    const HUG_PT: f32 = 3.0;
    /// Horizontal overlap needed, as a fraction of the narrower box.
    const MIN_OVERLAP: f32 = 0.60;

    for block in text {
        let overlap = rect.x1.min(block.rect.x1) - rect.x0.max(block.rect.x0);
        let narrower = rect.width().min(block.rect.width());
        if narrower <= 0.0 || overlap / narrower < MIN_OVERLAP {
            continue;
        }

        if block.rect.y1 >= rect.y0 - HUG_PT && block.rect.y0 < rect.y0 {
            rect.y0 = block.rect.y0 - 1.0;
        }
        if block.rect.y0 <= rect.y1 + HUG_PT && block.rect.y1 > rect.y1 {
            rect.y1 = block.rect.y1 + 1.0;
        }
    }
}

/// Ink bounding box of `rect` expanded by `margin_px`, clipped to `rect`.
pub fn trim_to_ink(raster: &Raster, rect: Rect, margin_px: u32) -> Rect {
    let (x0, y0, x1, y1) = raster.pixel_bounds(rect);

    let mut min_x = u32::MAX;
    let mut min_y = u32::MAX;
    let mut max_x = 0;
    let mut max_y = 0;
    let mut any = false;

    for y in y0..y1 {
        for x in x0..x1 {
            if raster.data[(y * raster.width + x) as usize] < TRIM_INK_THRESHOLD {
                any = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x + 1);
                max_y = max_y.max(y + 1);
            }
        }
    }

    if !any {
        return rect;
    }

    let margin = margin_px;
    let to_points = |px: u32| px as f32 / raster.scale;

    Rect::new(
        to_points(min_x.saturating_sub(margin)).max(rect.x0),
        to_points(min_y.saturating_sub(margin)).max(rect.y0),
        to_points(max_x + margin).min(rect.x1),
        to_points(max_y + margin).min(rect.y1),
    )
}

#[derive(Clone, Copy)]
enum Direction {
    Up,
    Down,
}

/// Walks from the system edge towards `cap`, stopping at the midpoint of a gap
/// to a genuinely distant block. Blocks inside the cap are notation (chords,
/// lyrics) and must not stop the walk.
fn vertical_bound(
    edge: f32,
    cap: f32,
    text: &[TextBlock],
    systems: &[System],
    index: usize,
    direction: Direction,
) -> f32 {
    let mut bound = edge + cap;

    let mut consider = |other_start: f32, other_end: f32| {
        let (near, far) = match direction {
            Direction::Up => (other_end, other_start),
            Direction::Down => (other_start, other_end),
        };
        let is_outside = match direction {
            Direction::Up => near < bound,
            Direction::Down => near > bound,
        };
        if !is_outside {
            return;
        }
        let beyond_cap = match direction {
            Direction::Up => (near + far) / 2.0 < bound,
            Direction::Down => (near + far) / 2.0 > bound,
        };
        if beyond_cap {
            let midpoint = (edge + near) / 2.0;
            bound = match direction {
                Direction::Up => bound.max(midpoint),
                Direction::Down => bound.min(midpoint),
            };
        }
    };

    for block in text {
        consider(block.rect.y0, block.rect.y1);
    }
    for (other_index, system) in systems.iter().enumerate() {
        if other_index != index {
            consider(system.rect.y0, system.rect.y1);
        }
    }

    bound
}

fn system_height(system: &System) -> f32 {
    system
        .staves
        .first()
        .map(|staff| (staff.ys[4] - staff.ys[0]).max(1.0))
        .unwrap_or(system.rect.height().max(1.0))
}
