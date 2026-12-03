mod common;

use std::path::Path;

use score2ebook_core::columns::detect_columns;
use score2ebook_core::model::{Rect, Staff, System};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::raster::{page_raster, Raster, VECTOR_INK_THRESHOLD};
use score2ebook_core::staves::find_staves;
use score2ebook_core::systems::{
    group_systems, group_systems_with_gap, merge_across_gutter, merge_short_systems,
};

fn page_raster_and_columns(path: &Path) -> (Raster, Vec<score2ebook_core::model::Rect>) {
    let doc = PdfDoc::open(path).unwrap();
    let (width, height) = doc.page(0).unwrap().size();
    let raster = page_raster(&doc, 0, 200.0).unwrap();
    let columns = detect_columns(&raster, (width, height));
    (raster, columns)
}

fn systems_of(path: &Path) -> Vec<System> {
    let (raster, columns) = page_raster_and_columns(path);
    let mut systems = Vec::new();
    for column in &columns {
        let staves = find_staves(&raster, *column);
        systems.extend(group_systems(staves, *column, &raster));
    }
    merge_across_gutter(systems)
}

fn merged_systems_of(path: &Path, screen_px_height: u32) -> Vec<System> {
    let (_, columns) = page_raster_and_columns(path);
    let px_per_pt = 1400.0 / columns[0].width();
    merge_short_systems(systems_of(path), screen_px_height, px_per_pt, &[])
}

#[test]
fn two_staves_on_a_shared_axis_form_one_system() {
    let f = common::build_fixture(common::FixtureKind::PianoSystem);
    let systems = systems_of(f.path());
    assert_eq!(systems.len(), 1);
    assert_eq!(systems[0].staves.len(), 2);
}

#[test]
fn the_scan_gap_groups_a_wider_grand_staff() {
    let first = Staff {
        ys: [100.0, 107.0, 114.0, 121.0, 128.0],
        x0: 40.0,
        x1: 440.0,
    };
    let second = Staff {
        ys: [175.6, 182.6, 189.6, 196.6, 203.6],
        x0: 40.0,
        x1: 440.0,
    };
    let raster = Raster {
        width: 800,
        height: 600,
        data: vec![255; 800 * 600],
        dpi: 200.0,
        scale: 200.0 / 72.0,
        ink_threshold: VECTOR_INK_THRESHOLD,
    };
    let column = Rect::new(0.0, 0.0, 800.0 / raster.scale, 600.0 / raster.scale);

    assert_eq!(
        group_systems(vec![first.clone(), second.clone()], column, &raster).len(),
        2
    );
    assert_eq!(
        group_systems_with_gap(vec![first, second], column, &raster, 2.0).len(),
        1
    );
}

#[test]
fn staves_far_apart_form_separate_systems() {
    let f = common::build_fixture(common::FixtureKind::TwoStaves);
    assert_eq!(systems_of(f.path()).len(), 2);
}

#[test]
fn short_adjacent_systems_merge_when_they_fit_one_screen() {
    let f = common::build_fixture(common::FixtureKind::TwoStaves);
    let merged = merged_systems_of(f.path(), 1872);
    assert_eq!(merged.len(), 1);
}

#[test]
fn pickup_fragment_keeps_full_column_width() {
    let f = common::build_fixture(common::FixtureKind::Pickup);
    let systems = systems_of(f.path());
    assert_eq!(systems.len(), 1);
    assert!(
        systems[0].rect.width() > 400.0,
        "width {}",
        systems[0].rect.width()
    );
}

#[test]
fn system_angle_is_taken_from_its_staves() {
    let f = common::build_fixture(common::FixtureKind::TwoStaves);
    let systems = systems_of(f.path());
    assert!(systems[0].angle_deg.abs() < 0.15);
}

#[test]
fn gutter_spanning_staff_is_one_system() {
    // Two-column prose plus one staff running across the gutter, x in 40..555.
    let f = common::build_fixture(common::FixtureKind::GutterStaff);
    let (raster, columns) = page_raster_and_columns(f.path());
    assert_eq!(columns.len(), 2, "prose columns: {columns:?}");

    let systems = systems_of(f.path());
    assert_eq!(systems.len(), 1);
    assert!(
        systems[0].rect.width() > 480.0,
        "width {}",
        systems[0].rect.width()
    );

    let column = columns
        .iter()
        .find(|column| {
            let (cx, _) = systems[0].rect.centre();
            cx >= column.x0 && cx <= column.x1
        })
        .copied()
        .unwrap_or(columns[0]);
    let regions = score2ebook_core::regions::build_regions(&systems, &[], column, &raster);
    assert_eq!(regions.len(), 1);
    assert!(
        regions[0].rect.width() > 480.0,
        "the crop was cut at the gutter: {}",
        regions[0].rect.width()
    );
}

#[test]
fn prose_between_systems_blocks_the_merge() {
    let f = common::build_fixture(common::FixtureKind::StavesWithProseBetween);
    let (raster, columns) = page_raster_and_columns(f.path());
    let staves = find_staves(&raster, columns[0]);
    let systems = group_systems(staves, columns[0], &raster);
    let blocks = score2ebook_core::textflow::build_blocks(
        PdfDoc::open(f.path())
            .unwrap()
            .page(0)
            .unwrap()
            .words()
            .unwrap(),
        (612.0, 792.0),
    );
    let merged = merge_short_systems(systems, 1872, 2.7, &blocks);
    assert_eq!(
        merged.len(),
        2,
        "prose between the staves must keep them apart"
    );
}

#[test]
fn staves_joined_by_a_barline_form_one_system() {
    let f = common::build_fixture(common::FixtureKind::TwoStavesJoinedByBar);
    let systems = systems_of(f.path());
    assert_eq!(systems.len(), 1, "{systems:?}");
    assert_eq!(systems[0].staves.len(), 2);
}

#[test]
fn a_barline_outside_the_shared_range_does_not_join() {
    let f = common::build_fixture(common::FixtureKind::TwoStavesBarOutsideOverlap);
    assert_eq!(systems_of(f.path()).len(), 2);
}
