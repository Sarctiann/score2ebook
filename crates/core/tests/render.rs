mod common;

use std::path::Path;

use score2ebook_core::columns::detect_columns;
use score2ebook_core::model::Region;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::raster::page_raster;
use score2ebook_core::regions::build_regions;
use score2ebook_core::render::{encode_png, render_region};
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
    let img = render_region(&doc, 0, region.rect, 0.0, 1400).unwrap();
    assert_eq!(img.width, 1400);
    assert!(img.height > 40 && img.height < 600, "height {}", img.height);
    assert_eq!(img.data.len() as u32, img.width * img.height);
}

#[test]
fn crop_does_not_upscale_a_tiny_region_beyond_1_5x() {
    let f = common::build_fixture(common::FixtureKind::Pickup);
    let (doc, region) = doc_and_region(f.path());
    let native = region.rect.width() * 300.0 / 72.0;
    let img = render_region(&doc, 0, region.rect, 0.0, 4000).unwrap();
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
    let img = render_region(&doc, 0, region.rect, 0.0, 1400).unwrap();
    let png = encode_png(&img).unwrap();
    let decoded = image::load_from_memory(&png).unwrap().to_luma8();
    assert_eq!(decoded.dimensions(), (img.width, img.height));
}

#[test]
fn crop_is_not_blank() {
    let f = common::build_fixture(common::FixtureKind::WithChords);
    let (doc, region) = doc_and_region(f.path());
    let img = render_region(&doc, 0, region.rect, 0.0, 800).unwrap();
    let dark = img.data.iter().filter(|&&p| p < 128).count();
    assert!(dark > 50, "only {dark} dark pixels");
}
