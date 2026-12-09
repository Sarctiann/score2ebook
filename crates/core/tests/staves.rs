mod common;

use std::path::Path;

use score2ebook_core::columns::detect_columns;
use score2ebook_core::model::{Rect, Staff};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::raster::{page_raster, Raster, SCAN_INK_THRESHOLD, VECTOR_INK_THRESHOLD};
use score2ebook_core::staves::{find_staves, find_staves_with_band, staff_angle};

#[test]
fn a_two_row_band_bridges_a_one_pixel_step() {
    let (width, height) = (400u32, 300u32);
    let mut data = vec![255u8; (width * height) as usize];
    for line in 0..5 {
        let base = 100 + line * 12;
        for x in 0..width {
            // The line wanders between two rows, as a scanned one does: each
            // single row is dotted, but a two-row band is continuous.
            let y = base + (x % 2);
            data[(y * width + x) as usize] = 0;
        }
    }
    let raster = Raster {
        width,
        height,
        data,
        dpi: 200.0,
        scale: 200.0 / 72.0,
        ink_threshold: VECTOR_INK_THRESHOLD,
    };
    let column = Rect::new(
        0.0,
        0.0,
        width as f32 / raster.scale,
        height as f32 / raster.scale,
    );

    assert!(find_staves(&raster, column).is_empty());
    assert_eq!(find_staves_with_band(&raster, column, 2).len(), 1);
}

#[test]
fn a_broken_scan_line_groups_with_the_scan_run_threshold() {
    let (width, height) = (400u32, 300u32);
    let mut data = vec![255u8; (width * height) as usize];
    for line in 0..5 {
        let base = 100 + line * 12;
        let start = line * 8;
        for x in start..start + 180 {
            data[(base * width + x) as usize] = 0;
        }
    }
    let raster = Raster {
        width,
        height,
        data,
        dpi: 200.0,
        scale: 200.0 / 72.0,
        ink_threshold: SCAN_INK_THRESHOLD,
    };
    let column = Rect::new(
        0.0,
        0.0,
        width as f32 / raster.scale,
        height as f32 / raster.scale,
    );

    assert!(find_staves(&raster, column).is_empty());
    assert_eq!(find_staves_with_band(&raster, column, 2).len(), 1);
}

#[test]
fn a_light_staff_line_needs_the_scan_threshold() {
    let (width, height) = (400u32, 300u32);
    let build = |threshold: u8| {
        let mut data = vec![255u8; (width * height) as usize];
        for line in 0..5 {
            let base = 100 + line * 12;
            for x in 0..width {
                data[(base * width + x) as usize] = 180;
            }
        }
        Raster {
            width,
            height,
            data,
            dpi: 200.0,
            scale: 200.0 / 72.0,
            ink_threshold: threshold,
        }
    };
    let column = Rect::new(
        0.0,
        0.0,
        width as f32 / (200.0 / 72.0),
        height as f32 / (200.0 / 72.0),
    );

    assert!(find_staves(&build(VECTOR_INK_THRESHOLD), column).is_empty());
    assert_eq!(find_staves(&build(SCAN_INK_THRESHOLD), column).len(), 1);
}

fn raster_and_staves(path: &Path) -> (Raster, Vec<Staff>) {
    let doc = PdfDoc::open(path).unwrap();
    let (width, height) = doc.page(0).unwrap().size();
    let raster = page_raster(&doc, 0, 200.0).unwrap();
    let columns = detect_columns(&raster, (width, height));
    let staves = columns
        .iter()
        .flat_map(|column| find_staves(&raster, *column))
        .collect();
    (raster, staves)
}

fn staves_of(path: &Path) -> Vec<Staff> {
    raster_and_staves(path).1
}

#[test]
fn finds_both_staves_in_fixture() {
    let f = common::build_fixture(common::FixtureKind::TwoStaves);
    let staves = staves_of(f.path());
    assert_eq!(staves.len(), 2);
    let gaps: Vec<f32> = staves[0].ys.windows(2).map(|w| w[1] - w[0]).collect();
    assert!(gaps.iter().all(|g| (g - 7.0).abs() < 0.5), "gaps: {gaps:?}");
    assert!(staves[1].ys[0] > staves[0].ys[4] + 50.0);
}

#[test]
fn pickup_survives_next_to_a_full_staff() {
    let f = common::build_fixture(common::FixtureKind::PickupAndStaff);
    let staves = staves_of(f.path());
    assert_eq!(staves.len(), 2, "staves: {staves:?}");
    let pickup = staves
        .iter()
        .find(|staff| staff.x1 - staff.x0 < 200.0)
        .expect("the pickup fragment");
    assert!(pickup.x1 - pickup.x0 > 100.0);
}

#[test]
fn ignores_a_single_page_wide_rule() {
    let f = common::build_fixture(common::FixtureKind::Rule);
    assert!(staves_of(f.path()).is_empty());
}

#[test]
fn reports_zero_angle_for_a_straight_staff() {
    let f = common::build_fixture(common::FixtureKind::TwoStaves);
    let (raster, staves) = raster_and_staves(f.path());
    let angle = staff_angle(&raster, &staves[0]);
    assert!(angle.abs() < 0.15, "angle: {angle}");
}

#[test]
fn broken_scan_lines_still_group_into_a_staff() {
    let (width, height) = (600u32, 200u32);
    let mut data = vec![255u8; (width * height) as usize];
    for line in 0..5 {
        let y = 40 + line * 10;
        for x in 0..width {
            if (x % 100) >= 98 {
                continue;
            }
            data[(y * width + x) as usize] = 0;
        }
    }
    let raster = score2ebook_core::raster::Raster {
        width,
        height,
        data,
        dpi: 200.0,
        scale: 200.0 / 72.0,
        ink_threshold: score2ebook_core::raster::SCAN_INK_THRESHOLD,
    };
    let staves = score2ebook_core::staves::find_staves_with_band(
        &raster,
        score2ebook_core::model::Rect::new(0.0, 0.0, width as f32 / raster.scale, height as f32 / raster.scale),
        2,
    );
    assert_eq!(staves.len(), 1, "{staves:?}");
}
