mod common;

use std::path::Path;

use score2ebook_core::columns::detect_columns;
use score2ebook_core::model::{BlockKind, Rect, Region, TextBlock};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::raster::page_raster;
use score2ebook_core::regions::{attach_captions, build_regions};
use score2ebook_core::staves::find_staves;
use score2ebook_core::systems::group_systems;
use score2ebook_core::textflow::{absorb, anchor_figures, build_blocks, order, FlowItem};

struct Page {
    blocks: Vec<TextBlock>,
    regions: Vec<Region>,
    columns: Vec<Rect>,
}

fn page_of(path: &Path) -> Page {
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

    let mut blocks = build_blocks(page.words().unwrap(), (width, height));
    let mut regions = build_regions(&systems, &blocks, columns[0], &raster);
    attach_captions(&mut regions, &blocks);
    blocks = absorb(blocks, &regions);

    Page {
        blocks,
        regions,
        columns,
    }
}

fn page_citing_example() -> Page {
    let f = common::build_fixture(common::FixtureKind::ExampleCiting);
    page_of(f.path())
}

#[test]
fn words_inside_a_region_are_absorbed() {
    let f = common::build_fixture(common::FixtureKind::WithChords);
    let page = page_of(f.path());
    assert!(!page.regions.is_empty());
    assert!(page
        .blocks
        .iter()
        .all(|b| !b.rect.intersects(&page.regions[0].rect)));
}

#[test]
fn reading_order_finishes_left_column_before_right() {
    let f = common::build_fixture(common::FixtureKind::TwoColumn);
    let page = page_of(f.path());
    let order = order(&page.blocks, &page.columns);

    let last_left = order
        .iter()
        .rposition(|&i| page.blocks[i].rect.x0 < 285.0)
        .expect("left column blocks");
    let first_right = order
        .iter()
        .position(|&i| page.blocks[i].rect.x0 > 300.0)
        .expect("right column blocks");
    assert!(first_right > last_left);
}

#[test]
fn figure_is_placed_after_the_paragraph_that_cites_it() {
    let page = page_citing_example();
    let order = order(&page.blocks, &page.columns);
    let flow = anchor_figures(&page.blocks, &order, &page.regions);

    let figure_at = flow
        .iter()
        .position(|item| matches!(item, FlowItem::Figure { .. }))
        .expect("a figure");
    let citing_at = flow
        .iter()
        .position(|item| match item {
            FlowItem::Text { block } => page.blocks[*block].text.contains("ejemplo 3-31"),
            FlowItem::Figure { .. } => false,
        })
        .expect("the citing paragraph");
    assert!(figure_at > citing_at);
    assert!(flow.len() >= citing_at + 2);
}

#[test]
fn cited_figure_carries_its_caption() {
    let page = page_citing_example();
    let order = order(&page.blocks, &page.columns);
    let flow = anchor_figures(&page.blocks, &order, &page.regions);

    let caption_at = flow
        .iter()
        .position(|item| match item {
            FlowItem::Text { block } => page.blocks[*block].kind == BlockKind::Caption,
            FlowItem::Figure { .. } => false,
        })
        .expect("the caption");
    let figure_at = flow
        .iter()
        .position(|item| matches!(item, FlowItem::Figure { .. }))
        .expect("the figure");

    assert_eq!(
        figure_at,
        caption_at + 1,
        "caption must sit immediately before its image: {flow:?}"
    );
    assert_eq!(
        flow.iter()
            .filter(|item| matches!(item, FlowItem::Text { block } if page.blocks[*block].kind == BlockKind::Caption))
            .count(),
        1,
        "the caption must appear exactly once"
    );
}

#[test]
fn caption_is_classified_and_not_duplicated() {
    let page = page_citing_example();
    let captions: Vec<_> = page
        .blocks
        .iter()
        .filter(|b| b.kind == BlockKind::Caption)
        .collect();
    assert_eq!(captions.len(), 1, "captions: {captions:?}");
    assert_eq!(captions[0].text.trim(), "Ejemplo 3-31");
}
