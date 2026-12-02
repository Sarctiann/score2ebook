use score2ebook_core::raster::Raster;
use score2ebook_core::scan::estimate_skew;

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
fn a_blank_page_reports_zero() {
    let raster = Raster {
        width: 10,
        height: 10,
        data: vec![255; 100],
        dpi: 200.0,
        scale: 200.0 / 72.0,
    };
    assert_eq!(estimate_skew(&raster), 0.0);
}
