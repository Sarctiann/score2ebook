mod common;

use std::path::Path;

use score2ebook_core::columns::detect_columns;
use score2ebook_core::model::{BlockKind, Rect, Region, System, TextBlock};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::raster::{page_raster, Raster};
use score2ebook_core::regions::{attach_captions, build_regions, trim_to_ink};
use score2ebook_core::staves::find_staves;
use score2ebook_core::systems::group_systems;
use score2ebook_core::textflow::absorb;

struct PageParts {
    raster: Raster,
    column: Rect,
    systems: Vec<System>,
    text: Vec<TextBlock>,
}

fn parts_of(path: &Path) -> PageParts {
    let doc = PdfDoc::open(path).unwrap();
    let page = doc.page(0).unwrap();
    let (width, height) = page.size();
    let raster = page_raster(&doc, 0, 200.0).unwrap();
    let columns = detect_columns(&raster, (width, height));

    let mut systems = Vec::new();
    for column in &columns {
        let staves = find_staves(&raster, *column);
        systems.extend(group_systems(staves, *column, &raster));
    }

    // Line clustering only. Task 9 owns the real block builder; these tests are
    // about region geometry.
    let mut text: Vec<TextBlock> = Vec::new();
    for word in page.words().unwrap() {
        let joins_last = text.last().is_some_and(|block: &TextBlock| {
            (block.rect.y0 - word.rect.y0).abs() < 3.0 && (block.rect.y1 - word.rect.y1).abs() < 3.0
        });
        if joins_last {
            let last = text.last_mut().expect("checked above");
            last.rect = last.rect.union(&word.rect);
            last.text.push(' ');
            last.text.push_str(&word.text);
        } else {
            text.push(TextBlock {
                id: 0,
                rect: word.rect,
                text: word.text,
                kind: BlockKind::Prose,
                translation: None,
            });
        }
    }
    for block in &mut text {
        if is_caption(&block.text) {
            block.kind = BlockKind::Caption;
        }
    }

    PageParts {
        raster,
        column: columns[0],
        systems,
        text,
    }
}

fn is_caption(text: &str) -> bool {
    let trimmed = text.trim();
    let Some(rest) = trimmed.strip_prefix("Ejemplo ") else {
        return false;
    };
    let mut parts = rest.split(['-', '–']);
    matches!(
        (parts.next(), parts.next(), parts.next()),
        (Some(a), Some(b), None) if a.trim().parse::<u32>().is_ok() && b.trim().parse::<u32>().is_ok()
    )
}

fn regions_of(path: &Path) -> Vec<Region> {
    let parts = parts_of(path);
    build_regions(&parts.systems, &parts.text, parts.column, &parts.raster)
}

fn regions_and_text(path: &Path) -> (Vec<Region>, Vec<TextBlock>) {
    let parts = parts_of(path);
    (
        build_regions(&parts.systems, &parts.text, parts.column, &parts.raster),
        parts.text,
    )
}

fn raster_and_regions(path: &Path) -> (Raster, Vec<Region>) {
    let parts = parts_of(path);
    (
        parts.raster.clone(),
        build_regions(&parts.systems, &parts.text, parts.column, &parts.raster),
    )
}

fn system_rect(path: &Path) -> Rect {
    parts_of(path).systems[0].rect
}

#[test]
fn region_includes_chord_symbol_above_the_staff() {
    let f = common::build_fixture(common::FixtureKind::WithChords);
    let regions = regions_of(f.path());
    assert_eq!(regions.len(), 1);
    assert!(
        regions[0].rect.y0 < system_rect(f.path()).y0 - 8.0,
        "region {:?} vs system {:?}",
        regions[0].rect,
        system_rect(f.path())
    );
}

#[test]
fn region_includes_lyrics_below_the_staff() {
    let f = common::build_fixture(common::FixtureKind::WithLyrics);
    let regions = regions_of(f.path());
    assert!(regions[0].rect.y1 > system_rect(f.path()).y1 + 8.0);
}

#[test]
fn region_never_overlaps_body_prose() {
    // At this stage a chord symbol is also a `Prose` block; only distance from
    // the staff tells body prose from notation. Body prose sits far above.
    let f = common::build_fixture(common::FixtureKind::WithChordsAndProse);
    let (regions, text) = regions_and_text(f.path());
    let system = system_rect(f.path());
    let body: Vec<_> = text
        .iter()
        .filter(|t| t.kind == BlockKind::Prose && t.rect.y1 < system.y0 - 60.0)
        .collect();
    assert!(!body.is_empty(), "fixture should have a body prose line");
    for region in &regions {
        for block in &body {
            assert!(
                region.rect.y0 >= block.rect.y1,
                "region {:?} reaches prose {:?}",
                region.rect,
                block.rect
            );
        }
    }
}

#[test]
fn horizontal_bounds_are_trimmed_to_ink_with_margin() {
    let f = common::build_fixture(common::FixtureKind::WithChords);
    let (raster, regions) = raster_and_regions(f.path());
    let ink = trim_to_ink(&raster, regions[0].rect, 6);
    assert!(ink.width() <= regions[0].rect.width());
}

#[test]
fn caption_above_the_system_is_recorded_on_its_region() {
    let f = common::build_fixture(common::FixtureKind::WithCaption);
    let (mut regions, text) = regions_and_text(f.path());
    let caption = text
        .iter()
        .find(|t| t.kind == BlockKind::Caption)
        .expect("caption block");
    attach_captions(&mut regions, &text);
    assert_eq!(regions[0].caption.as_deref(), Some("Ejemplo 3-31"));

    // The crop stops under the caption and the caption survives absorption.
    assert!(
        regions[0].rect.y0 >= caption.rect.y1,
        "region {:?} swallows the caption {:?}",
        regions[0].rect,
        caption.rect
    );
    let kept = score2ebook_core::textflow::absorb(text, &regions).0;
    assert!(kept
        .iter()
        .any(|b| b.kind == BlockKind::Caption && b.text.trim() == "Ejemplo 3-31"));
}

#[test]
fn the_region_takes_analysis_labels_below_the_staff() {
    let f = common::build_fixture(common::FixtureKind::WithAnalysisBelow);
    let parts = parts_of(f.path());
    let regions = build_regions(&parts.systems, &parts.text, parts.column, &parts.raster);

    let region = &regions[0];
    assert!(
        region.rect.y1 >= 396.0,
        "labels left out: {:?}",
        region.rect
    );

    let (kept, dropped) = absorb(parts.text.clone(), &regions);
    assert!(
        dropped.iter().any(|block| block.text.contains("tonalidad")),
        "the labels must join the image"
    );
    assert!(
        kept.iter().any(|block| block.text.contains("musica")),
        "the prose must stay text"
    );
}

#[test]
fn stacked_systems_do_not_share_crop_space() {
    let f = common::build_fixture(common::FixtureKind::CloselyStackedStaves);
    let parts = parts_of(f.path());
    assert_eq!(parts.systems.len(), 2, "two separate systems");
    let regions = build_regions(&parts.systems, &parts.text, parts.column, &parts.raster);

    assert_eq!(regions.len(), 2);
    assert!(
        regions[0].rect.y1 <= regions[1].rect.y0 + 0.01,
        "crops overlap: {:?} {:?}",
        regions[0].rect,
        regions[1].rect
    );
}
