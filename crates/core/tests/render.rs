mod common;

use std::path::Path;

use score2ebook_core::columns::detect_columns;
use score2ebook_core::model::Region;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::raster::page_raster;
use score2ebook_core::regions::build_regions;
use score2ebook_core::render::{crop_from_page, encode_png, render_region};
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
fn crop_does_not_upscale_a_tiny_region_beyond_1_5x() {
    let f = common::build_fixture(common::FixtureKind::Pickup);
    let (doc, region) = doc_and_region(f.path());
    let native = region.rect.width() * 300.0 / 72.0;
    let img = render_region(&doc, 0, region.rect, 0.0, 4000, 300.0).unwrap();
    assert!(
        (img.width as f32) <= native * 1.5 + 2.0,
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
    assert!(
        (0.7..1.3).contains(&ratio),
        "ink differs too much: {ratio}"
    );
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
