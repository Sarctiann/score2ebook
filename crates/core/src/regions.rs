//! Score regions: a system plus the notation hanging off it, never crossing into
//! prose.
//!
//! The load-bearing rule lives here: chord symbols, lyrics, dynamics and note
//! names are part of the picture, not text.

use crate::model::{Rect, Region, RegionKind, RegionSource, System, TextBlock};
use crate::raster::Raster;

/// Extra vertical room on each side, in staff heights.
const VERTICAL_CAP_STAFF_HEIGHTS: f32 = 1.5;
/// Pixels darker than this count as ink when trimming a crop.
const TRIM_INK_THRESHOLD: u8 = 200;
/// A caption within this distance above a region belongs to it, in PDF points.
const CAPTION_GAP_PT: f32 = 40.0;
/// A system sticking out of its column by more than this crosses the gutter.
const GUTTER_TOLERANCE_PT: f32 = 20.0;

pub fn build_regions(
    systems: &[System],
    text: &[TextBlock],
    column: Rect,
    raster: &Raster,
) -> Vec<Region> {
    let mut regions = Vec::new();

    for (index, system) in systems.iter().enumerate() {
        let cap = VERTICAL_CAP_STAFF_HEIGHTS * system_height(system);

        let y0 = vertical_bound(system.rect.y0, -cap, text, systems, index, column, Direction::Up);
        let y1 = vertical_bound(system.rect.y1, cap, text, systems, index, column, Direction::Down);
        // A caption squeezed right against the staff can collapse the bound past
        // the system itself; never emit an inverted crop.
        let (y0, y1) = if y1 > y0 {
            (y0, y1)
        } else {
            (system.rect.y0, system.rect.y1)
        };

        let mut rect = Rect::new(
            if system.rect.x0 < column.x0 - GUTTER_TOLERANCE_PT {
                system.rect.x0
            } else {
                column.x0
            },
            y0,
            if system.rect.x1 > column.x1 + GUTTER_TOLERANCE_PT {
                system.rect.x1
            } else {
                column.x1
            },
            y1,
        );
        grow_over_edge_labels(&mut rect, text);
        let trimmed = trim_to_ink(raster, rect, 6);
        let rect = Rect::new(trimmed.x0, rect.y0, trimmed.x1, rect.y1);

        regions.push(Region {
            id: regions.len() as u32 + 1,
            kind: RegionKind::Score,
            rect,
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
///
/// Growth is measured against the *original* edge and capped: growing the edge
/// first makes the next block "hug" it too, and the region eats the page.
fn grow_over_edge_labels(rect: &mut Rect, text: &[TextBlock]) {
    /// How close a block has to sit to count as hugging.
    const HUG_PT: f32 = 3.0;
    /// How far a region may grow to swallow a label.
    const MAX_GROWTH_PT: f32 = 24.0;
    /// Horizontal overlap needed, as a fraction of the narrower box.
    const MIN_OVERLAP: f32 = 0.60;

    let original = *rect;
    let mut y0 = original.y0;
    let mut y1 = original.y1;

    for block in text {
        // Captions are text by definition: the vertical bound already keeps the
        // crop clear of them, and growing over one would swallow it.
        if block.kind == crate::model::BlockKind::Caption {
            continue;
        }
        let overlap = original.x1.min(block.rect.x1) - original.x0.max(block.rect.x0);
        let narrower = original.width().min(block.rect.width());
        if narrower <= 0.0 || overlap / narrower < MIN_OVERLAP {
            continue;
        }

        let hugs_top = block.rect.y1 >= original.y0 - HUG_PT
            && block.rect.y1 <= original.y0 + HUG_PT
            && block.rect.y0 < original.y0;
        if hugs_top && block.rect.y0 >= original.y0 - MAX_GROWTH_PT {
            y0 = y0.min(block.rect.y0 - 1.0);
        }

        let hugs_bottom = block.rect.y0 >= original.y1 - HUG_PT
            && block.rect.y0 <= original.y1 + HUG_PT
            && block.rect.y1 > original.y1;
        if hugs_bottom && block.rect.y1 <= original.y1 + MAX_GROWTH_PT {
            y1 = y1.max(block.rect.y1 + 1.0);
        }
    }

    rect.y0 = y0;
    rect.y1 = y1;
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
/// lyrics) and must not stop the walk — except captions, which are always text
/// and always stay out of the image.
fn vertical_bound(
    edge: f32,
    cap: f32,
    text: &[TextBlock],
    systems: &[System],
    index: usize,
    column: Rect,
    direction: Direction,
) -> f32 {
    let mut bound = edge + cap;

    let mut consider = |other: Rect, always_obstructs: bool| {
        // A block in the other column cannot push this column's bound around.
        if other.x1 <= column.x0 || other.x0 >= column.x1 {
            return;
        }

        // Only blocks on the side we are walking towards can matter.
        let on_side = match direction {
            Direction::Up => other.y1 <= edge,
            Direction::Down => other.y0 >= edge,
        };
        if !on_side {
            return;
        }

        let near = match direction {
            Direction::Up => other.y1,
            Direction::Down => other.y0,
        };

        if always_obstructs {
            bound = match direction {
                Direction::Up => bound.max(near),
                Direction::Down => bound.min(near),
            };
            return;
        }

        let is_outside = match direction {
            Direction::Up => near < bound,
            Direction::Down => near > bound,
        };
        if !is_outside {
            return;
        }

        let centre = other.y0 + other.height() / 2.0;
        let beyond_cap = match direction {
            Direction::Up => centre < bound,
            Direction::Down => centre > bound,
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
        let is_caption = block.kind == crate::model::BlockKind::Caption;
        consider(block.rect, is_caption);
    }
    for (other_index, system) in systems.iter().enumerate() {
        if other_index != index {
            consider(system.rect, false);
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
