//! Score regions: a system plus the notation hanging off it, never crossing into
//! prose.
//!
//! The load-bearing rule lives here: chord symbols, lyrics, dynamics and note
//! names are part of the picture, not text.

use crate::model::{BlockKind, Rect, Region, RegionKind, RegionSource, System, TextBlock};
use crate::raster::{Raster, SCAN_INK_THRESHOLD};

/// Extra vertical room on each side, in staff heights.
const VERTICAL_CAP_STAFF_HEIGHTS: f32 = 1.5;
/// Pixels darker than this count as ink when trimming a crop.
const TRIM_INK_THRESHOLD: u8 = 200;
/// A caption within this distance above a region belongs to it, in PDF points.
const CAPTION_GAP_PT: f32 = 40.0;
/// A system sticking out of its column by more than this crosses the gutter.
const GUTTER_TOLERANCE_PT: f32 = 20.0;
/// How far past the staff an annotation block may pull the crop, in staff heights.
const ANNOTATION_REACH_STAFF_HEIGHTS: f32 = 2.5;
/// A label sits right under the staff; a bigger blank band means the next block
/// is something else (a title or the next example).
const ANNOTATION_GAP_STAFF_HEIGHTS: f32 = 0.9;
/// A block this close to the staff width, or inside it, is notation the score owns.
const STAFF_WIDTH_TOLERANCE_PT: f32 = 8.0;
/// A label narrower than this fraction of the staff is notation, not prose.
const NARROW_LABEL_FRACTION: f32 = 0.35;
/// How far a crop may grow to take a clipped label whole.
const MAX_LABEL_GROWTH_PT: f32 = 24.0;
/// Bound on the snap passes, so a pathological page cannot loop.
const SNAP_PASSES: usize = 8;

/// Bound on how far a scanned crop may reach into the right margin for ink
/// that has no OCR block: a chord label or fingering cut by the column clamp.
const SCAN_RIGHT_INK_PT: f32 = 24.0;
/// How far a scanned crop may reach into the left margin for ink with no OCR
/// block: the system brace and clefs live there.
const SCAN_LEFT_INK_PT: f32 = 24.0;

pub fn build_regions(
    systems: &[System],
    text: &[TextBlock],
    column: Rect,
    raster: &Raster,
) -> Vec<Region> {
    let mut regions = Vec::new();

    for (index, system) in systems.iter().enumerate() {
        let cap = VERTICAL_CAP_STAFF_HEIGHTS * system_height(system);

        let y0 = vertical_bound(
            system.rect.y0,
            -cap,
            text,
            systems,
            index,
            column,
            Direction::Up,
        );
        let y1 = vertical_bound(
            system.rect.y1,
            cap,
            text,
            systems,
            index,
            column,
            Direction::Down,
        );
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
        let staffs = staff_bounds(system);
        let rect = snap_rect(rect, staffs, column.width(), text);
        let rect =
            extend_over_annotations(rect, staffs, column.width(), system_height(system), text);
        let rect = grow_up_annotations(rect, staffs, column.width(), system_height(system), text);
        let rect = snap_rect(rect, staffs, column.width(), text);
        let rect = grow_left_labels(rect, staffs, column.width(), system_height(system), text);
        let rect = grow_right_labels(rect, staffs, column.width(), system_height(system), text);
        let rect = if raster.ink_threshold >= SCAN_INK_THRESHOLD {
            let rect = extend_to_right_ink(raster, rect, text, SCAN_RIGHT_INK_PT);
            extend_to_left_ink(raster, rect, text, SCAN_LEFT_INK_PT)
        } else {
            rect
        };

        // Neighbouring systems split the gap between them: their crops must not
        // overlap, and a label just above the next staff belongs to it.
        let up_limit = index
            .checked_sub(1)
            .and_then(|prev| systems.get(prev))
            .map(|prev| (staff_bounds(prev).y1 + staffs.y0) / 2.0);
        let down_limit = systems
            .get(index + 1)
            .map(|next| (staffs.y1 + staff_bounds(next).y0) / 2.0);
        let rect = Rect::new(
            rect.x0,
            up_limit.map_or(rect.y0, |limit| rect.y0.max(limit)),
            rect.x1,
            down_limit.map_or(rect.y1, |limit| rect.y1.min(limit)),
        );
        let rect = exclude_prose(rect, staffs, column.width(), text);
        // Prose exclusion can move an edge away from a nearby notation label.
        // Re-apply only the notation-specific growth after the guard.
        let rect = grow_up_annotations(rect, staffs, column.width(), system_height(system), text);
        let rect = grow_left_labels(rect, staffs, column.width(), system_height(system), text);
        let rect = grow_right_labels(rect, staffs, column.width(), system_height(system), text);

        regions.push(Region {
            id: regions.len() as u32 + 1,
            kind: RegionKind::Score,
            rect,
            system_ids: vec![index as u32],
            caption: None,
            source: RegionSource::Auto,
            angle_deg: None,
            math: None,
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

/// The staves' own extent. `build_system` widens a narrow system to its column,
/// and that widening is how side prose ends up inside the crop, so the snap
/// measures against the staves, not the system rect.
pub(crate) fn staff_bounds(system: &System) -> Rect {
    let mut staves = system.staves.iter();
    let Some(first) = staves.next() else {
        return system.rect;
    };
    staves.fold(staff_rect(first), |acc, staff| {
        acc.union(&staff_rect(staff))
    })
}

fn staff_rect(staff: &crate::model::Staff) -> Rect {
    Rect::new(staff.x0, staff.ys[0], staff.x1, staff.ys[4])
}

/// Grows one edge, by the smallest amount that takes `block` whole, within the
/// growth bound. Returns `None` when the block sticks out on several sides.
fn grow_over(rect: Rect, block: Rect) -> Option<Rect> {
    let candidates = [
        Rect::new(rect.x0, block.y0 - 1.0, rect.x1, rect.y1),
        Rect::new(rect.x0, rect.y0, rect.x1, block.y1 + 1.0),
        Rect::new(block.x0 - 1.0, rect.y0, rect.x1, rect.y1),
        Rect::new(rect.x0, rect.y0, block.x1 + 1.0, rect.y1),
    ];

    candidates
        .into_iter()
        .filter(|candidate| {
            candidate.x0 <= block.x0
                && candidate.y0 <= block.y0
                && candidate.x1 >= block.x1
                && candidate.y1 >= block.y1
        })
        .map(|candidate| {
            let growth = (candidate.width() - rect.width()).max(0.0)
                + (candidate.height() - rect.height()).max(0.0);
            (growth, candidate)
        })
        .filter(|(growth, _)| *growth > 0.0 && *growth <= MAX_LABEL_GROWTH_PT)
        .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
        .map(|(_, candidate)| candidate)
}

/// A Roman numeral, an instrument name or a tempo mark sits just left of the
/// staff. It belongs to the image: grow the left edge over short labels that
/// overlap the staff vertically.
fn grow_left_labels(
    mut rect: Rect,
    staffs: Rect,
    column_width: f32,
    staff_height: f32,
    blocks: &[TextBlock],
) -> Rect {
    let reach = staff_height * 1.5;
    let max_width = column_width * 0.2;

    for block in blocks {
        if block.kind == BlockKind::Caption || !is_short_notation_candidate(&block.text) {
            continue;
        }
        let overlap = block.rect.y1.min(staffs.y1) - block.rect.y0.max(staffs.y0);
        if overlap < block.rect.height() * 0.5 {
            continue;
        }
        if block.rect.width() > max_width {
            continue;
        }
        let gap = rect.x0 - block.rect.x1;
        if (-1.0..=reach).contains(&gap) {
            rect.x0 = rect.x0.min(block.rect.x0 - 1.0);
        }
    }

    rect
}

/// The same rule on the right: a short analysis label that sits beside the
/// staff belongs to the picture, not to the text flow.
fn grow_right_labels(
    mut rect: Rect,
    staffs: Rect,
    column_width: f32,
    staff_height: f32,
    blocks: &[TextBlock],
) -> Rect {
    let reach = staff_height * 1.5;
    let max_width = column_width * 0.2;

    for block in blocks {
        if block.kind == BlockKind::Caption {
            continue;
        }
        // Analysis labels carry a number (`3a mayor`); a stray prose word does
        // not, and must stay in the text flow.
        if !block.text.chars().any(|ch| ch.is_ascii_digit()) {
            continue;
        }
        let overlap = block.rect.y1.min(staffs.y1) - block.rect.y0.max(staffs.y0);
        let close_above = block.rect.y1 <= staffs.y0 && staffs.y0 - block.rect.y1 <= reach;
        let close_below = block.rect.y0 >= staffs.y1 && block.rect.y0 - staffs.y1 <= reach;
        if overlap < block.rect.height() * 0.5 && !close_above && !close_below {
            continue;
        }
        if block.rect.width() > max_width {
            continue;
        }
        let gap = block.rect.x0 - rect.x1;
        if (-1.0..=reach).contains(&gap) {
            rect.x1 = rect.x1.max(block.rect.x1 + 1.0);
        }
    }

    rect
}

/// A scan can lose a label from the OCR but leave its ink just past the column
/// clamp. Reach into that margin, but never past a surviving text block.
fn extend_to_right_ink(raster: &Raster, rect: Rect, text: &[TextBlock], max_pt: f32) -> Rect {
    let limit = rect.x1 + max_pt;
    let mut stop = limit;
    for block in text {
        let vertical = block.rect.y1 > rect.y0 && block.rect.y0 < rect.y1;
        if vertical && block.rect.x0 >= rect.x1 && block.rect.x0 < stop {
            stop = block.rect.x0;
        }
    }
    if stop <= rect.x1 {
        return rect;
    }

    let scale = raster.scale;
    let (_, y0, _, y1) = raster.pixel_bounds(rect);
    let x0 = (rect.x1 * scale).ceil().min(raster.width as f32) as u32;
    let x1 = (stop * scale).floor().min(raster.width as f32) as u32;
    let mut far = x0;
    let mut any = false;
    for y in y0..y1 {
        for x in x0..x1 {
            if raster.is_ink(x, y) {
                any = true;
                far = far.max(x + 1);
            }
        }
    }

    if !any {
        return rect;
    }
    let right = (far as f32 / scale).min(stop).max(rect.x1);
    Rect::new(rect.x0, rect.y0, right, rect.y1)
}

/// The system brace and clefs sit immediately left of the staves with no OCR
/// text. Grow the left edge over that ink, stopping before a text block.
fn extend_to_left_ink(raster: &Raster, rect: Rect, text: &[TextBlock], max_pt: f32) -> Rect {
    let limit = rect.x0 - max_pt;
    let mut stop = limit;
    for block in text {
        let vertical = block.rect.y1 > rect.y0 && block.rect.y0 < rect.y1;
        if vertical && block.rect.x1 <= rect.x0 && block.rect.x1 > stop {
            stop = block.rect.x1;
        }
    }
    if stop >= rect.x0 {
        return rect;
    }

    let scale = raster.scale;
    let (_, y0, _, y1) = raster.pixel_bounds(rect);
    let x0 = (stop * scale).floor().max(0.0) as u32;
    let x1 = (rect.x0 * scale).ceil().min(raster.width as f32) as u32;
    if x1 <= x0 {
        return rect;
    }
    let mut near = x1;
    let mut any = false;
    for y in y0..y1 {
        for x in x0..x1 {
            if raster.is_ink(x, y) {
                any = true;
                near = near.min(x);
            }
        }
    }

    if !any {
        return rect;
    }
    let left = (near as f32 / scale).max(stop).min(rect.x0);
    Rect::new(left, rect.y0, rect.x1, rect.y1)
}

/// Analysis labels below the staff are notation too: extend the crop over the
/// nearest narrow block, one at a time, until a wide block (prose) or the reach
/// limit stops it. Only blocks below the current edge count: a caption above
/// the staff must not block the downward walk.
fn extend_over_annotations(
    mut rect: Rect,
    staffs: Rect,
    column_width: f32,
    staff_height: f32,
    blocks: &[TextBlock],
) -> Rect {
    let reach = staff_height * ANNOTATION_REACH_STAFF_HEIGHTS;
    let start_bottom = rect.y1;

    for _ in 0..4 {
        let nearest = blocks
            .iter()
            .filter(|block| block.rect.x1 > staffs.x0 && block.rect.x0 < staffs.x1)
            .filter_map(|block| {
                let below = block.rect.y0 - rect.y1;
                let total = block.rect.y1 - start_bottom;
                (below >= 0.0 && below <= reach && total <= reach).then_some((below, block))
            })
            .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

        let Some((distance, block)) = nearest else {
            break;
        };
        let annotatable = block.kind == BlockKind::Prose;
        let narrow = block.rect.width() <= column_width * NARROW_LABEL_FRACTION;
        let inside_x = block.rect.x0 >= staffs.x0 - STAFF_WIDTH_TOLERANCE_PT
            && block.rect.x1 <= staffs.x1 + STAFF_WIDTH_TOLERANCE_PT;
        if !annotatable
            || distance > staff_height * ANNOTATION_GAP_STAFF_HEIGHTS
            || !narrow
            || !inside_x
        {
            break;
        }

        rect.y1 = block.rect.y1 + 1.0;
    }

    rect
}

/// Chord symbols and short analysis labels often sit just above the staff. Grow
/// upward over the nearest narrow notation label, but never over a caption or a
/// prose block.
fn grow_up_annotations(
    mut rect: Rect,
    staffs: Rect,
    column_width: f32,
    staff_height: f32,
    blocks: &[TextBlock],
) -> Rect {
    let reach = staff_height * ANNOTATION_REACH_STAFF_HEIGHTS;
    let start_top = rect.y0;

    for _ in 0..4 {
        let nearest = blocks
            .iter()
            .filter(|block| block.kind != BlockKind::Caption)
            .filter(|block| block.rect.x1 > staffs.x0 && block.rect.x0 < staffs.x1)
            .filter_map(|block| {
                let above = rect.y0 - block.rect.y1;
                let total = start_top - block.rect.y0;
                (above >= 0.0 && above <= reach && total <= reach).then_some((above, block))
            })
            .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

        let Some((distance, block)) = nearest else {
            break;
        };
        let narrow = block.rect.width() <= column_width * NARROW_LABEL_FRACTION;
        let inside_x = block.rect.x0 >= staffs.x0 - MAX_LABEL_GROWTH_PT
            && block.rect.x1 <= staffs.x1 + MAX_LABEL_GROWTH_PT;
        if distance > staff_height * ANNOTATION_GAP_STAFF_HEIGHTS
            || !narrow
            || !inside_x
            || !is_notation_label(&block.text)
            || block.rect.y0 - 1.0 > staffs.y0
        {
            break;
        }

        rect.y0 = block.rect.y0 - 1.0;
        rect.x0 = rect.x0.min(block.rect.x0 - 1.0);
        rect.x1 = rect.x1.max(block.rect.x1 + 1.0);
    }

    rect
}

fn is_notation_label(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 24 || text.split_whitespace().count() > 4 {
        return false;
    }
    let compact = text.split_whitespace().collect::<String>();
    let Some(first) = compact.chars().next() else {
        return false;
    };
    if !(first.is_ascii_uppercase() || first.is_ascii_digit()) {
        return false;
    }
    if compact
        .chars()
        .any(|ch| ch.is_ascii_punctuation() && !"#+/-()".contains(ch))
    {
        return false;
    }
    let has_digit = compact.chars().any(|ch| ch.is_ascii_digit());
    let letters = compact
        .chars()
        .filter(|ch| ch.is_ascii_alphabetic())
        .collect::<Vec<_>>();
    let all_upper = letters.iter().all(|ch| ch.is_ascii_uppercase());
    let note_like =
        compact.chars().count() <= 3 && letters.iter().all(|ch| "ABCDEFGabcdefg".contains(*ch));
    let folded = compact.to_ascii_lowercase();
    let suffix = ["sus", "maj", "min", "dim", "aug"]
        .iter()
        .any(|suffix| folded.contains(suffix));
    let short_upper_phrase = first.is_ascii_uppercase()
        && text.split_whitespace().count() <= 4
        && !text
            .chars()
            .any(|ch| matches!(ch, '.' | ',' | ';' | ':' | '¿' | '¡'));
    has_digit || all_upper || note_like || suffix || short_upper_phrase
}

fn is_short_notation_candidate(text: &str) -> bool {
    let text = text.trim();
    let words = text.split_whitespace().count();
    let sentence_punctuation = text
        .chars()
        .any(|ch| matches!(ch, '.' | ',' | ';' | ':' | '¿' | '¡'));
    let short_token = text.chars().count() <= 3 && !text.chars().any(char::is_whitespace);
    let short_label = words <= 3 && text.chars().count() <= 20 && !sentence_punctuation;
    short_token || short_label || is_notation_label(text)
}

/// Moves the region edges out of every block that must stay text. A short
/// notation label that straddles an edge is grown over instead, so `absorb`
/// takes it whole; anything else intersecting is pushed out.
fn snap_rect(mut rect: Rect, staffs: Rect, column_width: f32, blocks: &[TextBlock]) -> Rect {
    for _ in 0..SNAP_PASSES {
        let mut moved = false;

        for block in blocks {
            if !rect.intersects(&block.rect) {
                continue;
            }

            let inside_staff_width = block.rect.x0 >= staffs.x0 - STAFF_WIDTH_TOLERANCE_PT
                && block.rect.x1 <= staffs.x1 + STAFF_WIDTH_TOLERANCE_PT;
            let whole_inside = rect.x0 <= block.rect.x0
                && rect.y0 <= block.rect.y0
                && rect.x1 >= block.rect.x1
                && rect.y1 >= block.rect.y1;

            if block.kind != BlockKind::Caption && inside_staff_width {
                let narrow = block.rect.width() <= column_width * NARROW_LABEL_FRACTION;
                if narrow {
                    // Already whole inside: `absorb` claims it.
                    if whole_inside {
                        continue;
                    }
                    // A short label that straddles the edge is notation too: take
                    // it whole instead of leaving half of it in the image.
                    if let Some(grown) = grow_over(rect, block.rect) {
                        if grown != rect {
                            rect = grown;
                            moved = true;
                        }
                        continue;
                    }
                }
            }

            let candidates = [
                (
                    (block.rect.y1 - rect.y0).abs(),
                    Rect::new(rect.x0, block.rect.y1, rect.x1, rect.y1),
                ),
                (
                    (rect.y1 - block.rect.y0).abs(),
                    Rect::new(rect.x0, rect.y0, rect.x1, block.rect.y0),
                ),
                (
                    (block.rect.x1 - rect.x0).abs(),
                    Rect::new(block.rect.x1, rect.y0, rect.x1, rect.y1),
                ),
                (
                    (rect.x1 - block.rect.x0).abs(),
                    Rect::new(rect.x0, rect.y0, block.rect.x0, rect.y1),
                ),
            ];

            let best = candidates
                .into_iter()
                .filter(|(_, candidate)| {
                    candidate.width() > 0.0
                        && candidate.height() > 0.0
                        && candidate.x0 <= staffs.x0
                        && candidate.y0 <= staffs.y0
                        && candidate.x1 >= staffs.x1
                        && candidate.y1 >= staffs.y1
                })
                .min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

            if let Some((_, candidate)) = best {
                if candidate != rect {
                    rect = candidate;
                    moved = true;
                }
            }
        }

        if !moved {
            break;
        }
    }

    rect
}

/// Final guard against a crop touching surviving prose. Notation labels stay
/// with the score; wider text blocks are excluded whenever the staff can remain
/// wholly inside the crop.
fn exclude_prose(mut rect: Rect, staffs: Rect, column_width: f32, blocks: &[TextBlock]) -> Rect {
    for _ in 0..SNAP_PASSES {
        let mut moved = false;
        for block in blocks {
            if block.kind == BlockKind::Caption || !rect.intersects(&block.rect) {
                continue;
            }
            // Narrow tokens above or below a staff are notation candidates. A
            // narrow fragment with spaces or sentence punctuation is still prose
            // and must be excluded when the staff allows it.
            if block.rect.width() <= column_width * NARROW_LABEL_FRACTION
                && is_short_notation_candidate(&block.text)
            {
                continue;
            }

            let candidates = [
                (
                    (block.rect.y1 - rect.y0).abs(),
                    Rect::new(rect.x0, block.rect.y1, rect.x1, rect.y1),
                ),
                (
                    (rect.y1 - block.rect.y0).abs(),
                    Rect::new(rect.x0, rect.y0, rect.x1, block.rect.y0),
                ),
                (
                    (block.rect.x1 - rect.x0).abs(),
                    Rect::new(block.rect.x1, rect.y0, rect.x1, rect.y1),
                ),
                (
                    (rect.x1 - block.rect.x0).abs(),
                    Rect::new(rect.x0, rect.y0, block.rect.x0, rect.y1),
                ),
            ];
            let narrow_block = block.rect.width() <= column_width * NARROW_LABEL_FRACTION;
            let best = candidates
                .into_iter()
                .filter(|(_, candidate)| {
                    candidate.width() > 0.0
                        && candidate.height() > 0.0
                        && candidate.x0 <= staffs.x0
                        && candidate.y0 <= staffs.y0
                        && candidate.x1 >= staffs.x1
                        && candidate.y1 >= staffs.y1
                })
                .min_by(|a, b| {
                    let score = |(movement, candidate): &(f32, Rect)| {
                        let vertical = candidate.y0 != rect.y0 || candidate.y1 != rect.y1;
                        (narrow_block && vertical, *movement)
                    };
                    score(a)
                        .0
                        .cmp(&score(b).0)
                        .then_with(|| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal))
                });
            if let Some((_, candidate)) = best {
                if candidate != rect {
                    rect = candidate;
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
    rect
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BlockKind;

    fn block(kind: BlockKind, x0: f32, y0: f32, x1: f32, y1: f32) -> TextBlock {
        TextBlock {
            id: 0,
            rect: Rect::new(x0, y0, x1, y1),
            text: "texto".to_owned(),
            kind,
            translation: None,
        }
    }

    const SYSTEM: Rect = Rect {
        x0: 50.0,
        y0: 110.0,
        x1: 300.0,
        y1: 190.0,
    };

    #[test]
    fn a_region_stops_before_prose_on_its_right() {
        let rect = Rect::new(40.0, 90.0, 420.0, 210.0);
        let prose = block(BlockKind::Prose, 320.0, 120.0, 420.0, 200.0);

        let snapped = snap_rect(rect, SYSTEM, SYSTEM.width(), &[prose]);
        assert!(snapped.x1 <= 320.0, "prose left inside: {snapped:?}");
        assert_eq!(snapped.x0, 40.0);
        assert_eq!(snapped.y0, 90.0);
    }

    #[test]
    fn a_region_stops_below_prose_above_it() {
        let rect = Rect::new(40.0, 90.0, 320.0, 210.0);
        let prose = block(BlockKind::Prose, 30.0, 60.0, 330.0, 100.0);

        let snapped = snap_rect(rect, SYSTEM, SYSTEM.width(), &[prose]);
        assert!(snapped.y0 >= 100.0, "prose still clipped: {snapped:?}");
    }

    #[test]
    fn a_caption_is_pushed_out_like_prose() {
        let rect = Rect::new(40.0, 90.0, 320.0, 210.0);
        let caption = block(BlockKind::Caption, 60.0, 70.0, 200.0, 100.0);

        let snapped = snap_rect(rect, SYSTEM, SYSTEM.width(), &[caption]);
        assert!(snapped.y0 >= 100.0, "caption still clipped: {snapped:?}");
    }

    #[test]
    fn a_grown_notation_label_stays_absorbed() {
        let rect = Rect::new(40.0, 90.0, 320.0, 210.0);
        let chord = block(BlockKind::Prose, 70.0, 95.0, 140.0, 105.0);

        let snapped = snap_rect(rect, SYSTEM, SYSTEM.width(), &[chord]);
        assert_eq!(snapped, rect, "a label inside the crop must stay");
    }

    #[test]
    fn a_narrow_label_straddling_the_edge_is_included_whole() {
        let rect = Rect::new(40.0, 90.0, 320.0, 210.0);
        let label = block(BlockKind::Prose, 100.0, 80.0, 150.0, 95.0);

        let snapped = snap_rect(rect, SYSTEM, SYSTEM.width(), &[label]);
        assert!(snapped.y0 <= 80.0, "label still clipped: {snapped:?}");
    }

    #[test]
    fn a_wide_prose_block_above_the_staff_is_pushed_out() {
        let rect = Rect::new(40.0, 90.0, 320.0, 210.0);
        let prose = block(BlockKind::Prose, 60.0, 60.0, 280.0, 100.0);

        let snapped = snap_rect(rect, SYSTEM, SYSTEM.width(), &[prose]);
        assert!(snapped.y0 >= 100.0, "prose still clipped: {snapped:?}");
    }

    #[test]
    fn a_narrow_label_whose_centre_is_inside_but_sticks_out_is_taken_whole() {
        let rect = Rect::new(40.0, 90.0, 320.0, 210.0);
        let label = block(BlockKind::Prose, 100.0, 190.0, 170.0, 220.0);

        let snapped = snap_rect(rect, SYSTEM, SYSTEM.width(), &[label]);
        assert!(snapped.y1 >= 220.0, "label still clipped: {snapped:?}");
    }

    #[test]
    fn a_left_label_joins_the_crop() {
        let rect = Rect::new(60.0, 90.0, 320.0, 210.0);
        let label = block(BlockKind::Prose, 30.0, 120.0, 55.0, 130.0);

        let grown = grow_left_labels(rect, SYSTEM, 500.0, 20.0, &[label]);
        assert!(grown.x0 <= 30.0, "{grown:?}");
    }

    #[test]
    fn right_margin_ink_is_included() {
        let mut raster = Raster {
            width: 400,
            height: 300,
            data: vec![255; 400 * 300],
            dpi: 72.0,
            scale: 1.0,
            ink_threshold: SCAN_INK_THRESHOLD,
        };
        for y in 100..110 {
            for x in 310..315 {
                raster.data[(y * raster.width + x) as usize] = 0;
            }
        }
        let rect = Rect::new(40.0, 90.0, 300.0, 120.0);
        let extended = extend_to_right_ink(&raster, rect, &[], 24.0);
        assert!(extended.x1 >= 315.0, "{extended:?}");
    }

    #[test]
    fn a_text_block_stops_the_right_margin() {
        let mut raster = Raster {
            width: 400,
            height: 300,
            data: vec![255; 400 * 300],
            dpi: 72.0,
            scale: 1.0,
            ink_threshold: SCAN_INK_THRESHOLD,
        };
        for y in 100..110 {
            for x in 302..315 {
                raster.data[(y * raster.width + x) as usize] = 0;
            }
        }
        let rect = Rect::new(40.0, 90.0, 300.0, 120.0);
        let prose = block(BlockKind::Prose, 305.0, 100.0, 320.0, 110.0);
        let extended = extend_to_right_ink(&raster, rect, &[prose], 24.0);
        assert!(extended.x1 <= 305.0, "{extended:?}");
        assert!(extended.x1 >= 304.0, "{extended:?}");
    }
    #[test]
    fn left_margin_ink_is_included() {
        let mut raster = Raster {
            width: 400,
            height: 300,
            data: vec![255; 400 * 300],
            dpi: 72.0,
            scale: 1.0,
            ink_threshold: SCAN_INK_THRESHOLD,
        };
        for y in 90..120 {
            for x in 30..35 {
                raster.data[(y * raster.width + x) as usize] = 0;
            }
        }
        let rect = Rect::new(40.0, 90.0, 300.0, 120.0);
        let extended = extend_to_left_ink(&raster, rect, &[], 24.0);
        assert!(extended.x0 <= 30.0, "{extended:?}");
    }

    #[test]
    fn a_text_block_stops_the_left_margin() {
        let mut raster = Raster {
            width: 400,
            height: 300,
            data: vec![255; 400 * 300],
            dpi: 72.0,
            scale: 1.0,
            ink_threshold: SCAN_INK_THRESHOLD,
        };
        for y in 90..120 {
            for x in 25..38 {
                raster.data[(y * raster.width + x) as usize] = 0;
            }
        }
        let rect = Rect::new(40.0, 90.0, 300.0, 120.0);
        let prose = block(BlockKind::Prose, 15.0, 95.0, 30.0, 105.0);
        let extended = extend_to_left_ink(&raster, rect, &[prose], 24.0);
        assert!(extended.x0 >= 30.0, "{extended:?}");
        assert!(extended.x0 <= 31.0, "{extended:?}");
    }

    #[test]
    fn a_right_label_joins_the_crop() {
        let rect = Rect::new(60.0, 90.0, 320.0, 210.0);
        let mut label = block(BlockKind::Prose, 319.0, 120.0, 360.0, 130.0);
        label.text = "3a mayor".to_owned();

        let grown = grow_right_labels(rect, SYSTEM, 500.0, 20.0, &[label]);
        assert!(grown.x1 >= 360.0, "{grown:?}");
    }

    #[test]
    fn a_right_label_above_the_staff_joins_the_crop() {
        let rect = Rect::new(60.0, 90.0, 320.0, 210.0);
        let mut label = block(BlockKind::Prose, 319.0, 95.0, 335.0, 105.0);
        label.text = "7a".to_owned();

        let grown = grow_right_labels(rect, SYSTEM, 500.0, 20.0, &[label]);
        assert!(grown.x1 >= 335.0, "{grown:?}");
    }

    #[test]
    fn wide_prose_on_the_right_stays_out() {
        let rect = Rect::new(60.0, 90.0, 320.0, 210.0);
        let prose = block(BlockKind::Prose, 318.0, 100.0, 500.0, 160.0);

        let grown = grow_right_labels(rect, SYSTEM, 500.0, 20.0, &[prose]);
        assert_eq!(grown, rect);
    }

    #[test]
    fn a_prose_phrase_on_the_left_stays_out() {
        let rect = Rect::new(60.0, 90.0, 320.0, 210.0);
        let mut prose = block(BlockKind::Prose, 0.0, 120.0, 55.0, 129.0);
        prose.text = "synthetic prose phrase".to_owned();

        let grown = grow_left_labels(rect, SYSTEM, 500.0, 20.0, &[prose]);
        assert_eq!(grown, rect);
    }

    #[test]
    fn wide_prose_on_the_left_stays_out() {
        let rect = Rect::new(60.0, 90.0, 320.0, 210.0);
        let prose = block(BlockKind::Prose, 0.0, 120.0, 200.0, 130.0);

        let grown = grow_left_labels(rect, SYSTEM, 500.0, 20.0, &[prose]);
        assert_eq!(grown, rect);
    }

    #[test]
    fn a_short_chord_label_above_the_staff_joins_the_crop() {
        let rect = Rect::new(40.0, 90.0, 320.0, 210.0);
        let mut chord = block(BlockKind::Prose, 100.0, 70.0, 150.0, 82.0);
        chord.text = "G7".to_owned();

        let grown = grow_up_annotations(rect, SYSTEM, 500.0, 20.0, &[chord]);
        assert!(grown.y0 <= 70.0, "{grown:?}");
    }

    #[test]
    fn a_short_label_above_the_right_edge_is_included_horizontally() {
        let rect = Rect::new(40.0, 90.0, 320.0, 210.0);
        let staffs = Rect::new(50.0, 110.0, 320.0, 190.0);
        let mut chord = block(BlockKind::Prose, 314.0, 70.0, 326.0, 82.0);
        chord.text = "7a".to_owned();

        let grown = grow_up_annotations(rect, staffs, 500.0, 20.0, &[chord]);
        assert!(grown.y0 <= 70.0, "{grown:?}");
        assert!(grown.x1 >= 326.0, "{grown:?}");
    }

    #[test]
    fn an_analysis_label_with_a_roman_numeral_is_notation() {
        let rect = Rect::new(40.0, 90.0, 320.0, 210.0);
        let mut label = block(BlockKind::Prose, 100.0, 60.0, 180.0, 72.0);
        label.text = "II synthetic mode".to_owned();

        let grown = grow_up_annotations(rect, SYSTEM, 500.0, 20.0, &[label]);
        assert!(grown.y0 <= 60.0, "{grown:?}");
    }

    #[test]
    fn a_caption_above_the_staff_stays_out() {
        let rect = Rect::new(40.0, 90.0, 320.0, 210.0);
        let caption = block(BlockKind::Caption, 100.0, 70.0, 180.0, 82.0);

        let grown = grow_up_annotations(rect, SYSTEM, 500.0, 20.0, &[caption]);
        assert_eq!(grown, rect);
    }

    #[test]
    fn wide_prose_above_the_staff_stays_out() {
        let rect = Rect::new(40.0, 90.0, 320.0, 210.0);
        let prose = block(BlockKind::Prose, 60.0, 60.0, 280.0, 82.0);

        let grown = grow_up_annotations(rect, SYSTEM, 500.0, 20.0, &[prose]);
        assert_eq!(grown, rect);
    }

    #[test]
    fn a_title_below_stops_the_extension() {
        let rect = Rect::new(40.0, 90.0, 320.0, 210.0);
        let label = block(BlockKind::Prose, 100.0, 220.0, 160.0, 230.0);
        let title = block(BlockKind::Subheading, 100.0, 250.0, 200.0, 264.0);

        let extended = extend_over_annotations(rect, SYSTEM, 500.0, 20.0, &[title, label]);
        assert!(extended.y1 >= 230.0, "{extended:?}");
        assert!(extended.y1 < 250.0, "the title was taken: {extended:?}");
    }

    #[test]
    fn a_final_crop_excludes_prose_above_the_staff() {
        let rect = Rect::new(40.0, 78.0, 320.0, 140.0);
        let staffs = Rect::new(50.0, 88.0, 300.0, 108.0);
        let prose = block(BlockKind::Prose, 60.0, 50.0, 280.0, 85.5);

        let cleaned = exclude_prose(rect, staffs, SYSTEM.width(), &[prose]);
        assert!(cleaned.y0 >= 85.5, "{cleaned:?}");
        assert!(cleaned.y0 <= staffs.y0, "staff cut: {cleaned:?}");
    }

    #[test]
    fn a_final_crop_excludes_narrow_prose_with_spaces() {
        let rect = Rect::new(40.0, 90.0, 320.0, 140.0);
        let staffs = Rect::new(50.0, 100.0, 300.0, 120.0);
        let mut prose = block(BlockKind::Prose, 60.0, 85.0, 130.0, 95.0);
        prose.text = "synthetic fragment.".to_owned();

        let cleaned = exclude_prose(rect, staffs, 500.0, &[prose]);
        assert!(cleaned.y0 >= 95.0, "{cleaned:?}");
        assert!(cleaned.y0 <= staffs.y0, "staff cut: {cleaned:?}");
    }

    #[test]
    fn a_final_crop_prefers_horizontal_exclusion_for_narrow_prose() {
        let rect = Rect::new(40.0, 90.0, 320.0, 140.0);
        let staffs = Rect::new(160.0, 100.0, 300.0, 120.0);
        let mut prose = block(BlockKind::Prose, 60.0, 85.0, 130.0, 95.0);
        prose.text = "synthetic fragment.".to_owned();

        let cleaned = exclude_prose(rect, staffs, 500.0, &[prose]);
        assert!(cleaned.x0 >= 130.0, "{cleaned:?}");
        assert_eq!(cleaned.y0, rect.y0);
    }

    #[test]
    fn a_real_shaped_narrow_prose_fragment_is_excluded_horizontally() {
        let rect = Rect::new(61.88, 405.12, 584.16, 476.48);
        let staffs = Rect::new(166.56, 424.48, 584.16, 447.68);
        let mut prose = block(BlockKind::Prose, 63.36, 407.52, 132.96, 417.6);
        prose.text = "synthetic fragment.".to_owned();

        let cleaned = exclude_prose(rect, staffs, 522.28, &[prose]);
        assert!(cleaned.x0 >= 132.96, "{cleaned:?}");
        assert!(cleaned.y0 <= 405.12, "{cleaned:?}");
    }

    #[test]
    fn a_final_crop_keeps_short_interval_labels() {
        let rect = Rect::new(40.0, 90.0, 320.0, 140.0);
        let staffs = Rect::new(50.0, 100.0, 300.0, 120.0);
        let mut label = block(BlockKind::Prose, 60.0, 85.0, 130.0, 95.0);
        label.text = "5th interval".to_owned();

        let cleaned = exclude_prose(rect, staffs, 500.0, &[label]);
        assert_eq!(cleaned, rect);
    }

    #[test]
    fn a_final_crop_keeps_the_staff_when_prose_cannot_be_excluded() {
        let rect = Rect::new(40.0, 78.0, 320.0, 140.0);
        let staffs = Rect::new(50.0, 88.0, 300.0, 108.0);
        let prose = block(BlockKind::Prose, 60.0, 80.0, 280.0, 120.0);

        let cleaned = exclude_prose(rect, staffs, SYSTEM.width(), &[prose]);
        assert_eq!(cleaned, rect);
    }

    #[test]
    fn prose_over_the_staff_leaves_the_region_unchanged() {
        let rect = Rect::new(40.0, 90.0, 320.0, 210.0);
        let prose = block(BlockKind::Prose, 10.0, 120.0, 60.0, 180.0);

        let snapped = snap_rect(rect, SYSTEM, SYSTEM.width(), &[prose]);
        assert_eq!(
            snapped, rect,
            "no push can clear this without cutting the system"
        );
    }
}
