//! The text box as an area tool: group the text inside it, split what the box
//! cuts, and let absorption apply.

use score2ebook_core::model::*;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_core::raster::Raster;
use score2ebook_core::textbox::{crop_upscaled, regroup};
use score2ebook_core::textflow::{resolve_flow, FlowItem};
use score2ebook_testkit::{build_fixture, FixtureKind};

fn detected(kind: FixtureKind) -> (tempfile::TempDir, PdfDoc, Document) {
    let dir = tempfile::tempdir().unwrap();
    let fixture = build_fixture(kind);
    let path = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &path).unwrap();
    let pdf = PdfDoc::open(&path).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    (dir, pdf, doc)
}

fn block(id: u32, rect: Rect, text: &str, kind: BlockKind) -> TextBlock {
    TextBlock {
        id,
        rect,
        text: text.to_owned(),
        kind,
        translation: None,
    }
}

/// One page with two prose blocks and a score region over x 40..300,
/// y 190..300. The saved flow is reversed on purpose.
fn page() -> Page {
    Page {
        index: 0,
        size: (595.0, 842.0),
        kind: PageKind::Vector,
        columns: vec![Rect::new(40.0, 40.0, 555.0, 800.0)],
        text: vec![
            block(
                1,
                Rect::new(40.0, 60.0, 555.0, 96.0),
                "prosa uno",
                BlockKind::Prose,
            ),
            block(
                2,
                Rect::new(40.0, 400.0, 555.0, 436.0),
                "prosa dos",
                BlockKind::Prose,
            ),
        ],
        systems: Vec::new(),
        regions: vec![Region {
            id: 1,
            kind: RegionKind::Score,
            rect: Rect::new(40.0, 190.0, 300.0, 300.0),
            system_ids: Vec::new(),
            caption: None,
            source: RegionSource::Auto,
            angle_deg: None,
            math: None,
        }],
        absorbed_blocks: 0,
        absorbed: Vec::new(),
        skew_deg: 0.0,
        findings: Vec::new(),
        review: ReviewStatus::Pending,
        flow: Some(vec![FlowRef::Text { block: 2 }, FlowRef::Text { block: 1 }]),
        translation: None,
        text_repair: None,
    }
}

#[test]
fn a_box_over_the_top_lines_of_a_block_splits_it() {
    let (_dir, pdf, mut doc) = detected(FixtureKind::ProseOnly);
    // One block spanning the two detected prose lines, as detection would make
    // when the gap between them is small enough to join.
    let first = doc.pages[0].text[1].clone();
    let second = doc.pages[0].text[2].clone();
    let joined = block(
        9,
        first.rect.union(&second.rect),
        &format!("{} {}", first.text, second.text),
        BlockKind::Prose,
    );
    doc.pages[0].text = vec![joined.clone()];
    doc.pages[0].flow = None;

    // The box covers the first line only.
    let mut page = doc.pages[0].clone();
    let group = regroup(&pdf, &mut page, first.rect.expand(2.0, 1.0)).unwrap();

    assert_eq!(group.split, 1, "{group:?}");
    assert_eq!(group.merged, 0);
    let texts: Vec<&str> = page.text.iter().map(|item| item.text.as_str()).collect();
    assert!(
        texts.contains(&first.text.as_str()),
        "the boxed line is its own block: {texts:?}"
    );
    assert!(
        texts.contains(&second.text.as_str()),
        "the rest stays in the old block: {texts:?}"
    );
    assert_eq!(page.text.len(), 2);
    assert!(page.text.iter().any(|item| item.id == joined.id));
    assert_ne!(group.first, Some(joined.id));
}

#[test]
fn a_box_over_whole_blocks_groups_them_into_one() {
    let (_dir, pdf, mut doc) = detected(FixtureKind::ProseOnly);
    let caption = doc.pages[0].text[0].clone();
    let prose = doc.pages[0].text[1].clone();
    doc.pages[0].text = vec![caption.clone(), prose.clone()];
    let mut page = doc.pages[0].clone();
    let area = caption.rect.union(&prose.rect).expand(4.0, 4.0);

    let group = regroup(&pdf, &mut page, area).unwrap();

    assert_eq!(group.merged, 2, "{group:?}");
    assert_eq!(group.split, 0);
    assert_eq!(page.text.len(), 1);
    let grouped = &page.text[0];
    assert_eq!(grouped.id, group.first.unwrap());
    assert_eq!(grouped.text, format!("{} {}", caption.text, prose.text));
}

#[test]
fn a_box_over_a_word_no_block_owns_groups_it() {
    let (_dir, pdf, mut doc) = detected(FixtureKind::ProseOnly);
    let prose = doc.pages[0].text[1].clone();
    doc.pages[0].text.clear();
    let mut page = doc.pages[0].clone();

    let group = regroup(&pdf, &mut page, prose.rect.expand(2.0, 2.0)).unwrap();

    assert!(group.first.is_some());
    assert_eq!(page.text.len(), 1);
    assert_eq!(page.text[0].text, prose.text);
    assert_eq!(group.merged + group.split, 0);
}

#[test]
fn a_box_inside_a_crop_is_absorbed() {
    let mut page = page();
    // A block inside the score region.
    page.text = vec![block(
        1,
        Rect::new(60.0, 210.0, 280.0, 250.0),
        "letra del ejemplo",
        BlockKind::Note,
    )];
    page.flow = None;

    // The block is fully inside the box, so the group inherits its text and
    // absorption takes it.
    let pdf = pdf_fixture();
    let group = regroup(&pdf, &mut page, Rect::new(60.0, 210.0, 280.0, 250.0)).unwrap();
    assert_eq!(group.absorbed, 1, "{group:?}");
    assert!(page.text.is_empty());
    assert!(page
        .absorbed
        .iter()
        .any(|item| item.text == "letra del ejemplo"));
}

fn pdf_fixture() -> PdfDoc {
    let fixture = build_fixture(FixtureKind::ProseOnly);
    PdfDoc::open(fixture.path()).unwrap()
}

#[test]
fn the_manual_order_survives_a_grouping() {
    let (_dir, pdf, mut doc) = detected(FixtureKind::ProseOnly);
    let prose = doc.pages[0].text[1].clone(); // id 2, between id 1 and 3
    doc.pages[0].flow = Some(vec![
        FlowRef::Text { block: 4 },
        FlowRef::Text { block: 1 },
        FlowRef::Text { block: 2 },
        FlowRef::Text { block: 3 },
    ]);
    let mut page = doc.pages[0].clone();

    let group = regroup(&pdf, &mut page, prose.rect.expand(2.0, 2.0)).unwrap();

    let order: Vec<usize> = (0..page.text.len()).collect();
    let resolved: Vec<u32> = resolve_flow(&page.text, &page.regions, &order, page.flow.as_deref())
        .into_iter()
        .map(|item| match item {
            FlowItem::Text { block } => page.text[block].id,
            FlowItem::Figure { region } => 100 + page.regions[region].id,
        })
        .collect();

    // The boxed block is gone and the group takes its place; the moved block 4
    // still comes first and block 3 still follows.
    assert_eq!(
        resolved,
        vec![4, 1, group.first.unwrap(), 3],
        "{resolved:?}"
    );
}

#[test]
fn a_degenerate_or_out_of_page_box_is_refused() {
    let (_dir, pdf, doc) = detected(FixtureKind::ProseOnly);
    let mut page = doc.pages[0].clone();
    for rect in [
        Rect::new(10.0, 10.0, 14.0, 14.0),
        Rect::new(-40.0, 10.0, 100.0, 100.0),
        Rect::new(100.0, 100.0, 900.0, 200.0),
    ] {
        assert!(regroup(&pdf, &mut page, rect).is_err(), "{rect:?}");
    }
}

#[test]
fn a_raster_without_a_scale_cannot_be_cropped() {
    let raster = Raster {
        width: 100,
        height: 100,
        data: vec![255; 10_000],
        dpi: 0.0,
        scale: 0.0,
        ink_threshold: 128,
    };
    assert!(crop_upscaled(&raster, Rect::new(10.0, 20.0, 30.0, 40.0)).is_none());
}

#[test]
fn a_crop_is_upscaled_twice_and_reports_its_page_origin() {
    let raster = Raster {
        width: 100,
        height: 100,
        data: vec![255; 10_000],
        dpi: 150.0,
        scale: 2.0,
        ink_threshold: 128,
    };
    let crop = crop_upscaled(&raster, Rect::new(10.0, 20.0, 30.0, 40.0)).unwrap();
    assert_eq!((crop.raster.width, crop.raster.height), (80, 80));
    assert!((crop.raster.scale - 4.0).abs() < f32::EPSILON);
    assert_eq!(crop.origin, (10.0, 20.0));
}
