//! Grouping staves into systems and merging short ones for a 6" screen.

use crate::model::{Rect, Staff, System, TextBlock};
use crate::raster::Raster;
use crate::staves::staff_angle;

/// A staff is four spaces tall; every threshold is expressed in those units.
const STAFF_HEIGHT_SPACES: f32 = 4.0;
/// Staves closer than this share a system (a bracketed piano system).
pub const GROUP_GAP_STAFF_HEIGHTS: f32 = 1.5;
/// Scans have a wider grand-staff gap than the born-digital book.
pub const SCAN_GROUP_GAP_STAFF_HEIGHTS: f32 = 2.0;
/// Separate systems closer than this are candidates for merging.
const MERGE_GAP_STAFF_HEIGHTS: f32 = 4.0;
/// A merged system may not exceed this fraction of one screen.
const SCREEN_BUDGET: f32 = 0.55;
/// Systems narrower than this fraction of their column are widened (pickups).
const MIN_WIDTH_FRACTION: f32 = 0.60;
/// Two halves of one system are at most this far apart across a gutter.
const GUTTER_MAX_PT: f32 = 40.0;
/// A barline covers most of the gutter; a scan can break it by a pixel or two.
const BAR_MIN_COVERAGE: f32 = 0.80;
const BAR_MAX_GAP_PX: u32 = 2;
/// A run wider than this is a filled block or a thick rule, not a bar.
const BAR_MAX_WIDTH_PT: f32 = 3.0;

pub fn group_systems(staves: Vec<Staff>, column: Rect, raster: &Raster) -> Vec<System> {
    group_systems_with_gap(staves, column, raster, GROUP_GAP_STAFF_HEIGHTS)
}

/// Same grouping, with the grand-staff gap as a parameter. Scans use 2.0.
pub fn group_systems_with_gap(
    staves: Vec<Staff>,
    column: Rect,
    raster: &Raster,
    gap_staff_heights: f32,
) -> Vec<System> {
    let mut groups: Vec<Vec<Staff>> = Vec::new();

    for staff in staves {
        let joins_last = groups.last().is_some_and(|group| {
            group.last().is_some_and(|last| {
                x_overlap(last, &staff) >= 0.80
                    && (staff.ys[0] - last.ys[4] <= gap_staff_heights * staff_height(last)
                        || joined_by_bar(raster, last, &staff))
            })
        });

        if joins_last {
            groups.last_mut().expect("checked above").push(staff);
        } else {
            groups.push(vec![staff]);
        }
    }

    groups
        .into_iter()
        .map(|group| build_system(group, column, raster))
        .collect()
}

pub fn merge_short_systems(
    systems: Vec<System>,
    screen_px_height: u32,
    px_per_pt: f32,
    text: &[TextBlock],
) -> Vec<System> {
    let mut merged: Vec<System> = Vec::new();

    for system in systems {
        match merged.last_mut() {
            Some(last) => {
                let gap = system.rect.y0 - last.rect.y1;
                let union = last.rect.union(&system.rect);
                let fits = union.height() * px_per_pt <= SCREEN_BUDGET * screen_px_height as f32;
                // Prose and captions between two systems belong to the page, not
                // to the image: never merge across them.
                let clear = !text
                    .iter()
                    .any(|block| block.rect.y0 >= last.rect.y1 && block.rect.y1 <= system.rect.y0);

                if gap <= MERGE_GAP_STAFF_HEIGHTS * system_height(last) && fits && clear {
                    last.rect = union;
                    last.staves.extend(system.staves);
                    last.angle_deg = (last.angle_deg + system.angle_deg) / 2.0;
                } else {
                    merged.push(system);
                }
            }
            None => merged.push(system),
        }
    }

    merged
}

/// Systems that straddle a gutter arrive as two halves, one per column band.
/// Join them back when the geometry is unambiguous, so a full-width example is
/// never cut in two images.
pub fn merge_across_gutter(systems: Vec<System>) -> Vec<System> {
    let mut merged: Vec<System> = Vec::new();

    'outer: for system in systems {
        for existing in merged.iter_mut() {
            if stitches(existing, &system) {
                existing.rect = existing.rect.union(&system.rect);
                existing.staves.extend(system.staves.clone());
                existing.angle_deg = (existing.angle_deg + system.angle_deg) / 2.0;
                continue 'outer;
            }
        }
        merged.push(system);
    }

    merged.sort_by(|a, b| {
        a.rect
            .y0
            .partial_cmp(&b.rect.y0)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    merged
}

fn stitches(a: &System, b: &System) -> bool {
    let overlap = (a.rect.y1.min(b.rect.y1) - a.rect.y0.max(b.rect.y0)).max(0.0);
    let shortest = a.rect.height().min(b.rect.height()).max(f32::EPSILON);
    if overlap / shortest < 0.60 || a.staves.len() != b.staves.len() {
        return false;
    }

    let gap = (a.rect.x0 - b.rect.x1).max(b.rect.x0 - a.rect.x1);
    if gap > GUTTER_MAX_PT {
        return false;
    }

    a.staves.iter().zip(&b.staves).all(|(left, right)| {
        (left.ys[0] - right.ys[0]).abs() <= (left.ys[4] - left.ys[0]).max(1.0) / 4.0
    })
}

fn build_system(group: Vec<Staff>, column: Rect, raster: &Raster) -> System {
    let rect = group.iter().fold(staff_rect(&group[0]), |acc, staff| {
        acc.union(&staff_rect(staff))
    });

    let width = rect.width();
    let rect = if width < column.width() * MIN_WIDTH_FRACTION {
        Rect::new(column.x0, rect.y0, column.x1, rect.y1)
    } else {
        rect
    };

    let angle_deg = if group.is_empty() {
        0.0
    } else {
        group
            .iter()
            .map(|staff| staff_angle(raster, staff))
            .sum::<f32>()
            / group.len() as f32
    };

    System {
        rect: rect.expand(2.0, 2.0),
        staves: group,
        angle_deg,
    }
}

fn staff_rect(staff: &Staff) -> Rect {
    Rect::new(staff.x0, staff.ys[0], staff.x1, staff.ys[4])
}

fn staff_height(staff: &Staff) -> f32 {
    (staff.ys[4] - staff.ys[0]).max(f32::EPSILON)
}

fn system_height(system: &System) -> f32 {
    system
        .staves
        .first()
        .map(staff_height)
        .unwrap_or(STAFF_HEIGHT_SPACES)
}

fn x_overlap(a: &Staff, b: &Staff) -> f32 {
    let overlap = a.x1.min(b.x1) - a.x0.max(b.x0);
    let shortest = (a.x1 - a.x0).min(b.x1 - b.x0);
    if overlap <= 0.0 || shortest <= 0.0 {
        0.0
    } else {
        overlap / shortest
    }
}

/// A barline or a straight bracket bridges the gutter between two staves. Look
/// for a dark vertical run in their shared x range: it must cover most of the
/// gutter and stay bar-thin (a filled block is not a bar).
fn joined_by_bar(raster: &Raster, upper: &Staff, lower: &Staff) -> bool {
    let shared = upper.x1.min(lower.x1) - upper.x0.max(lower.x0);
    let narrower = (upper.x1 - upper.x0).min(lower.x1 - lower.x0);
    if shared <= 0.0 || shared / narrower.max(f32::EPSILON) < 0.5 {
        return false;
    }

    let scale = raster.scale;
    let band_top = (upper.ys[4] * scale).ceil().max(0.0) as u32;
    let band_bottom = (lower.ys[0] * scale)
        .floor()
        .min((raster.height - 1) as f32) as u32;
    if band_bottom <= band_top + 2 {
        return false;
    }

    let px0 = (upper.x0.max(lower.x0) * scale).floor().max(0.0) as u32;
    let px1 = (upper.x1.min(lower.x1) * scale)
        .ceil()
        .min(raster.width as f32) as u32;
    let band = band_bottom - band_top;
    let mut run_start: Option<u32> = None;
    let mut widest = 0;

    for x in px0..px1 {
        let mut dark = 0;
        let mut gap = 0;
        let mut broken = false;

        for y in band_top..band_bottom {
            let value = raster.data[(y * raster.width + x) as usize];
            if value < raster.ink_threshold {
                dark += 1;
                gap = 0;
            } else {
                gap += 1;
                if gap > BAR_MAX_GAP_PX {
                    broken = true;
                    break;
                }
            }
        }

        let qualifies = !broken && dark as f32 >= BAR_MIN_COVERAGE * band as f32;
        if qualifies {
            let start = *run_start.get_or_insert(x);
            widest = widest.max(x + 1 - start);
        } else {
            run_start = None;
        }
    }

    widest > 0 && (widest as f32 / scale) <= BAR_MAX_WIDTH_PT
}
