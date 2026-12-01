//! Grouping staves into systems and merging short ones for a 6" screen.

use crate::model::{Rect, Staff, System};
use crate::raster::Raster;
use crate::staves::staff_angle;

/// A staff is four spaces tall; every threshold is expressed in those units.
const STAFF_HEIGHT_SPACES: f32 = 4.0;
/// Staves closer than this share a system (a bracketed piano system).
const GROUP_GAP_STAFF_HEIGHTS: f32 = 1.5;
/// Separate systems closer than this are candidates for merging.
const MERGE_GAP_STAFF_HEIGHTS: f32 = 4.0;
/// A merged system may not exceed this fraction of one screen.
const SCREEN_BUDGET: f32 = 0.55;
/// Systems narrower than this fraction of their column are widened (pickups).
const MIN_WIDTH_FRACTION: f32 = 0.60;

pub fn group_systems(staves: Vec<Staff>, column: Rect, raster: &Raster) -> Vec<System> {
    let mut groups: Vec<Vec<Staff>> = Vec::new();

    for staff in staves {
        let joins_last = groups.last().is_some_and(|group| {
            group.last().is_some_and(|last| {
                x_overlap(last, &staff) >= 0.80
                    && staff.ys[0] - last.ys[4]
                        <= GROUP_GAP_STAFF_HEIGHTS * staff_height(last)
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
) -> Vec<System> {
    let mut merged: Vec<System> = Vec::new();

    for system in systems {
        match merged.last_mut() {
            Some(last) => {
                let gap = system.rect.y0 - last.rect.y1;
                let union = last.rect.union(&system.rect);
                let fits = union.height() * px_per_pt <= SCREEN_BUDGET * screen_px_height as f32;

                if gap <= MERGE_GAP_STAFF_HEIGHTS * system_height(last) && fits {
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
