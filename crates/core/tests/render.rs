mod common;

use std::path::Path;

use score2ebook_core::columns::detect_columns;
use score2ebook_core::model::{Rect, Region};
use score2ebook_core::pdf::{Gray8, PdfDoc};
use score2ebook_core::raster::page_raster;
use score2ebook_core::regions::build_regions;
use score2ebook_core::render::{crop_from_page, crop_rotated_from_page, encode_png, render_region};
use score2ebook_core::staves::find_staves;
use score2ebook_core::systems::group_systems;

fn doc_and_region(path: &Path) -> (PdfDoc, Region) {
    let doc = PdfDoc::open(path).unwrap();
    let page = doc.page(0).unwrap();
    let (width, height) = page.size();
    let raster = page_raster(&doc, 0, 200.0).unwrap();
    let columns = detect_columns(&raster, (width, height));
    let staves = find_staves(&raster, columns[0]);
    let systems = group_systems(staves, columns[0], &raster);
    let regions = build_regions(&systems, &[], columns[0], &raster);
    (doc, regions.into_iter().next().unwrap())
}

#[test]
fn crop_has_target_width_and_is_grayscale() {
    let f = common::build_fixture(common::FixtureKind::WithChords);
    let (doc, region) = doc_and_region(f.path());
    let img = render_region(&doc, 0, region.rect, 0.0, 1400, 300.0).unwrap();
    assert_eq!(img.width, 1400);
    assert!(img.height > 40 && img.height < 600, "height {}", img.height);
    assert_eq!(img.data.len() as u32, img.width * img.height);
}

#[test]
fn crop_does_not_upscale_a_tiny_region_beyond_2x() {
    let f = common::build_fixture(common::FixtureKind::Pickup);
    let (doc, region) = doc_and_region(f.path());
    let native = region.rect.width() * 300.0 / 72.0;
    let img = render_region(&doc, 0, region.rect, 0.0, 4000, 300.0).unwrap();
    assert!(
        (img.width as f32) <= native * 2.0 + 2.0,
        "width {} vs native {native}",
        img.width
    );
}

#[test]
fn png_round_trips_through_the_image_crate() {
    let f = common::build_fixture(common::FixtureKind::WithChords);
    let (doc, region) = doc_and_region(f.path());
    let img = render_region(&doc, 0, region.rect, 0.0, 1400, 300.0).unwrap();
    let png = encode_png(&img).unwrap();
    let decoded = image::load_from_memory(&png).unwrap().to_luma8();
    assert_eq!(decoded.dimensions(), (img.width, img.height));
}

#[test]
fn dpi_sets_the_native_ceiling() {
    let f = common::build_fixture(common::FixtureKind::Pickup);
    let (doc, region) = doc_and_region(f.path());
    let at_300 = render_region(&doc, 0, region.rect, 0.0, 4000, 300.0).unwrap();
    let at_100 = render_region(&doc, 0, region.rect, 0.0, 4000, 100.0).unwrap();
    assert!(
        at_100.width * 2 < at_300.width,
        "100 dpi {} vs 300 dpi {}",
        at_100.width,
        at_300.width
    );
}

#[test]
fn page_crop_matches_the_per_region_path() {
    let f = common::build_fixture(common::FixtureKind::WithChords);
    let (doc, region) = doc_and_region(f.path());
    let scale = 300.0 / 72.0;
    let page = doc
        .page(0)
        .unwrap()
        .pixmap([scale, 0.0, 0.0, scale, 0.0, 0.0])
        .unwrap();

    let cropped = crop_from_page(&page, scale, region.rect, 1400, 300.0).unwrap();
    let direct = render_region(&doc, 0, region.rect, 0.0, 1400, 300.0).unwrap();

    assert_eq!(cropped.width, direct.width);
    assert!(
        (cropped.height as i64 - direct.height as i64).abs() <= 2,
        "heights {} vs {}",
        cropped.height,
        direct.height
    );
    let dark_cropped = cropped.data.iter().filter(|&&p| p < 128).count();
    let dark_direct = direct.data.iter().filter(|&&p| p < 128).count();
    let ratio = dark_cropped as f32 / dark_direct.max(1) as f32;
    assert!((0.7..1.3).contains(&ratio), "ink differs too much: {ratio}");
}

#[test]
fn crop_is_not_blank() {
    let f = common::build_fixture(common::FixtureKind::WithChords);
    let (doc, region) = doc_and_region(f.path());
    let img = render_region(&doc, 0, region.rect, 0.0, 800, 300.0).unwrap();
    let dark = img.data.iter().filter(|&&p| p < 128).count();
    assert!(dark > 50, "only {dark} dark pixels");
}

#[test]
fn colour_rendering_keeps_the_colour() {
    let f = common::build_fixture(common::FixtureKind::ColorPatch);
    let doc = PdfDoc::open(f.path()).unwrap();
    // The fixture paints x 100..300, y(bottom) 700..800: top-origin 42..142.
    let rect = score2ebook_core::model::Rect::new(110.0, 52.0, 290.0, 132.0);

    let rgb =
        score2ebook_core::render::render_region_color(&doc, 0, rect, 0.0, 400, 150.0).unwrap();
    let first = &rgb.data[..3];
    assert!(
        first[0] > 200 && first[1] < 60 && first[2] < 60,
        "the red patch lost its colour: {first:?}"
    );

    let gray = render_region(&doc, 0, rect, 0.0, 400, 150.0).unwrap();
    let first = gray.data[0];
    assert!(
        gray.data.iter().all(|&value| value == first) && first < 200,
        "red must flatten to one gray value, got {first}"
    );
}

#[test]
fn png_colour_type_follows_the_image() {
    let gray = score2ebook_core::render::Image::Gray(score2ebook_core::pdf::Gray8 {
        width: 1,
        height: 1,
        data: vec![128],
    })
    .encode_png()
    .unwrap();
    assert_eq!(gray[25], 0, "grayscale PNG colour type");

    let rgb = score2ebook_core::render::Image::Rgb(score2ebook_core::pdf::Rgb8 {
        width: 1,
        height: 1,
        data: vec![255, 0, 0],
    })
    .encode_png()
    .unwrap();
    assert_eq!(rgb[25], 2, "RGB PNG colour type");
}

fn tilted_staff(degrees: f32) -> Gray8 {
    let (width, height) = (400u32, 300u32);
    let mut data = vec![255u8; (width * height) as usize];
    for base in [60.0f32, 110.0, 160.0, 210.0, 260.0] {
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
    Gray8 { width, height, data }
}

#[test]
fn a_rotated_crop_levels_a_tilted_staff() {
    let page = tilted_staff(2.0);
    let rect = Rect::new(0.0, 40.0, 400.0, 290.0);
    let crop = crop_rotated_from_page(&page, 1.0, rect, -2.0, 400, 72.0).unwrap();
    // A tilted line spreads 400 px over ~14 rows; a level one fills a few rows.
    let wide_rows = (0..crop.height)
        .filter(|&y| {
            let ink = (0..crop.width)
                .filter(|&x| crop.data[(y * crop.width + x) as usize] < 128)
                .count();
            ink as u32 > crop.width * 3 / 4
        })
        .count();
    assert!(wide_rows >= 3, "level staff rows: {wide_rows}");
}

#[test]
fn rotation_does_not_pull_in_neighbours() {
    let (width, height) = (400u32, 300u32);
    let mut data = vec![255u8; (width * height) as usize];
    for y in 0..30 {
        for x in 0..width {
            data[(y * width + x) as usize] = 0;
        }
    }
    let page = Gray8 { width, height, data };
    let rect = Rect::new(0.0, 40.0, 400.0, 290.0);
    let crop = crop_rotated_from_page(&page, 1.0, rect, 8.0, 400, 72.0).unwrap();
    assert_eq!(crop.data[0], 255, "a neighbour leaked into the corner");
}
