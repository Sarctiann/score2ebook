mod common;

use std::path::Path;

use score2ebook_core::columns::detect_columns;
use score2ebook_core::model::System;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::raster::{page_raster, Raster};
use score2ebook_core::staves::find_staves;
use score2ebook_core::systems::{group_systems, merge_short_systems};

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
    systems
}

fn merged_systems_of(path: &Path, screen_px_height: u32) -> Vec<System> {
    let (_, columns) = page_raster_and_columns(path);
    let px_per_pt = 1400.0 / columns[0].width();
    merge_short_systems(systems_of(path), screen_px_height, px_per_pt)
}

#[test]
fn two_staves_on_a_shared_axis_form_one_system() {
    let f = common::build_fixture(common::FixtureKind::PianoSystem);
    let systems = systems_of(f.path());
    assert_eq!(systems.len(), 1);
    assert_eq!(systems[0].staves.len(), 2);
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
    // Two-column page with one staff running across the gutter, x in 40..555.
    let f = common::build_fixture(common::FixtureKind::GutterStaff);
    let (_, columns) = page_raster_and_columns(f.path());
    assert_eq!(columns.len(), 1, "a full-width staff fills the gutter");

    let systems = systems_of(f.path());
    assert_eq!(systems.len(), 1);
    assert!(
        systems[0].rect.width() > 480.0,
        "width {}",
        systems[0].rect.width()
    );
}
