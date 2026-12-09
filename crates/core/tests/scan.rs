use score2ebook_core::model::Rect;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::raster::{page_raster, Raster, SCAN_INK_THRESHOLD, VECTOR_INK_THRESHOLD};
use score2ebook_core::scan::{
    deskewed_raster, estimate_skew, frame_angle, image_dpi, mask_margins, rotated_size,
};

fn slanted(degrees: f32) -> Raster {
    let (width, height) = (600u32, 800u32);
    let mut data = vec![255u8; (width * height) as usize];
    for line in 0..20 {
        let base = 40.0 + line as f32 * 35.0;
        for x in 0..width {
            let y = base + x as f32 * degrees.to_radians().tan();
            for dy in 0..2 {
                let y = y.round() as i32 + dy;
                if (0..height as i32).contains(&y) {
                    data[(y as u32 * width + x) as usize] = 0;
                }
            }
        }
    }
    Raster {
        width,
        height,
        data,
        dpi: 200.0,
        scale: 200.0 / 72.0,
        ink_threshold: VECTOR_INK_THRESHOLD,
    }
}

#[test]
fn a_slanted_page_reports_the_opposite_angle() {
    let estimate = estimate_skew(&slanted(0.6));
    assert!((estimate + 0.6).abs() < 0.15, "{estimate}");
}

#[test]
fn a_straight_page_reports_zero() {
    let estimate = estimate_skew(&slanted(0.0));
    assert!(estimate.abs() < 0.15, "{estimate}");
}

#[test]
fn rotated_size_grows_by_the_bounding_box() {
    assert_eq!(rotated_size((612.0, 792.0), 0.0), (612.0, 792.0));
    let (w, h) = rotated_size((612.0, 792.0), 90.0);
    assert!((w - 792.0).abs() < 0.01 && (h - 612.0).abs() < 0.01);
    let (w, h) = rotated_size((612.0, 792.0), 0.5);
    assert!(w > 612.0 && h > 792.0);
}

#[test]
fn masking_paints_the_outer_margins_white() {
    let mut raster = slanted(0.0);
    mask_margins(&mut raster);
    assert!(!raster.is_ink(0, raster.height / 2));
    assert!(!raster.is_ink(raster.width - 1, raster.height / 2));
    assert!(!raster.is_ink(raster.width / 2, 0));
    assert!(!raster.is_ink(raster.width / 2, raster.height - 1));
}

#[test]
fn a_filled_panel_covers_more_of_the_page_than_lines() {
    let mut panel = Raster {
        width: 100,
        height: 100,
        data: vec![255; 100 * 100],
        dpi: 72.0,
        scale: 1.0,
        ink_threshold: SCAN_INK_THRESHOLD,
    };
    for y in 20..60 {
        for x in 10..90 {
            panel.data[(y * panel.width + x) as usize] = 0;
        }
    }
    assert!(panel.filled_fraction() > 0.2, "{}", panel.filled_fraction());
    assert!(slanted(0.0).filled_fraction() < 0.1);
}

#[test]
fn the_right_mask_keeps_content_near_the_edge() {
    let mut raster = Raster {
        width: 100,
        height: 100,
        data: vec![255; 100 * 100],
        dpi: 72.0,
        scale: 1.0,
        ink_threshold: 200,
    };
    raster.data[50 * raster.width as usize + 97] = 0;
    raster.data[50 * raster.width as usize + 99] = 0;
    mask_margins(&mut raster);
    assert!(raster.is_ink(97, 50), "content 3% from the right was erased");
    assert!(!raster.is_ink(99, 50), "the outer 2% stays masked");
}

#[test]
fn a_zero_skew_render_matches_a_plain_page_raster() {
    let fixture = score2ebook_testkit::build_fixture(score2ebook_testkit::FixtureKind::ChapterPage);
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    let plain = page_raster(&pdf, 0, 200.0).unwrap();
    let deskewed = deskewed_raster(&pdf, 0, 200.0, 0.0).unwrap();
    assert_eq!(
        (deskewed.width, deskewed.height),
        (plain.width, plain.height)
    );
}

#[test]
fn scans_use_a_lighter_ink_threshold() {
    let fixture = score2ebook_testkit::build_fixture(score2ebook_testkit::FixtureKind::ChapterPage);
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    assert_eq!(
        page_raster(&pdf, 0, 200.0).unwrap().ink_threshold,
        VECTOR_INK_THRESHOLD
    );
    assert_eq!(
        deskewed_raster(&pdf, 0, 200.0, 0.0).unwrap().ink_threshold,
        SCAN_INK_THRESHOLD
    );
}

#[test]
fn a_vector_page_has_no_native_image_dpi() {
    let fixture = score2ebook_testkit::build_fixture(score2ebook_testkit::FixtureKind::ChapterPage);
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    assert_eq!(image_dpi(&pdf, 0).unwrap(), 200.0);
}

#[test]
fn a_blank_page_reports_zero() {
    let raster = Raster {
        width: 10,
        height: 10,
        data: vec![255; 100],
        dpi: 200.0,
        scale: 200.0 / 72.0,
        ink_threshold: VECTOR_INK_THRESHOLD,
    };
    assert_eq!(estimate_skew(&raster), 0.0);
}

fn slanted_wide(degrees: f32) -> Raster {
    let (width, height) = (600u32, 800u32);
    let mut data = vec![255u8; (width * height) as usize];
    for line in 0..6 {
        let base = 60.0 + line as f32 * 120.0;
        for x in 0..width {
            let y = base + x as f32 * degrees.to_radians().tan();
            for dy in 0..2 {
                let y = y.round() as i32 + dy;
                if (0..height as i32).contains(&y) {
                    data[(y as u32 * width + x) as usize] = 0;
                }
            }
        }
    }
    Raster {
        width,
        height,
        data,
        dpi: 200.0,
        scale: 200.0 / 72.0,
        ink_threshold: VECTOR_INK_THRESHOLD,
    }
}

#[test]
fn a_page_rotated_by_eight_degrees_is_leveled() {
    let estimate = estimate_skew(&slanted_wide(8.0));
    assert!((estimate + 8.0).abs() < 0.2, "{estimate}");
}

#[test]
fn vertical_rules_do_not_invent_an_angle() {
    let mut raster = slanted_wide(0.0);
    raster.data.fill(255);
    for x in (0..600).step_by(40) {
        for y in 0..800 {
            raster.data[y * 600 + x] = 0;
        }
    }
    let estimate = estimate_skew(&raster);
    assert!(estimate.abs() < 0.15, "{estimate}");
}

#[test]
fn a_tilted_frame_reports_its_angle() {
    let mut raster = slanted_wide(0.0);
    raster.data.fill(255);
    for x in 0..600 {
        for base in [100.0f32, 500.0] {
            let y = base + x as f32 * 2.0f32.to_radians().tan();
            for dy in 0..2 {
                let y = y.round() as i32 + dy;
                if (0..800).contains(&y) {
                    raster.data[(y as u32 * 600 + x) as usize] = 0;
                }
            }
        }
    }
    let angle = frame_angle(&raster, Rect::new(0.0, 60.0, 600.0, 560.0));
    assert!((angle + 2.0).abs() < 0.2, "{angle}");
}

#[test]
fn a_region_with_no_long_runs_has_no_frame_angle() {
    let mut raster = slanted_wide(0.0);
    raster.data.fill(255);
    for x in (0..600).step_by(40) {
        for y in 100..500 {
            raster.data[(y * 600 + x) as usize] = 0;
        }
    }
    let angle = frame_angle(&raster, Rect::new(0.0, 60.0, 600.0, 560.0));
    assert_eq!(angle, 0.0);
}
