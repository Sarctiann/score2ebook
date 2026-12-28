//! Structural edits on a detected page: merge, split, reclassify.

use score2ebook_core::edit::{self, Axis, Edit, ItemKind};
use score2ebook_core::epub::ChapterItem;
use score2ebook_core::model::*;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{
    build_epub, detect_pages, render_all, render_page_crops, Options,
};
use score2ebook_core::project::{Project, Settings, UiSettings, PROJECT_VERSION};
use score2ebook_testkit::{build_fixture, FixtureKind};

fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
    Rect::new(x0, y0, x1, y1)
}

fn text(id: u32, rect: Rect, content: &str, kind: BlockKind) -> TextBlock {
    TextBlock {
        id,
        rect,
        text: content.to_owned(),
        kind,
        translation: None,
    }
}

fn region(id: u32, rect: Rect, kind: RegionKind) -> Region {
    Region {
        id,
        kind,
        rect,
        system_ids: Vec::new(),
        caption: None,
        source: RegionSource::Auto,
        angle_deg: None,
        math: None,
    }
}

fn system(rect: Rect) -> System {
    System {
        rect,
        staves: Vec::new(),
        angle_deg: 0.0,
    }
}

/// One vector page, one column, two paragraphs of prose and no regions.
fn page() -> Page {
    Page {
        index: 0,
        size: (595.0, 842.0),
        kind: PageKind::Vector,
        columns: vec![rect(40.0, 40.0, 555.0, 800.0)],
        text: vec![
            text(
                1,
                rect(40.0, 60.0, 555.0, 96.0),
                "La armonía funcional explica el movimiento de las voces",
                BlockKind::Prose,
            ),
            text(
                2,
                rect(40.0, 120.0, 555.0, 150.0),
                "Los acordes de séptima resuelven por quinta descendente",
                BlockKind::Prose,
            ),
        ],
        systems: Vec::new(),
        regions: Vec::new(),
        absorbed_blocks: 0,
        absorbed: Vec::new(),
        skew_deg: 0.0,
        findings: Vec::new(),
        review: ReviewStatus::Pending,
        flow: None,
        translation: None,
        text_repair: None,
    }
}

fn text_ref(block: u32) -> FlowRef {
    FlowRef::Text { block }
}

fn region_ref(region: u32) -> FlowRef {
    FlowRef::Region { region }
}

#[test]
fn merging_two_text_blocks_keeps_one_id_and_both_texts() {
    let mut page = page();
    let id = edit::merge_text_blocks(&mut page, 1, 2).unwrap();

    assert_eq!(id, 1);
    assert_eq!(page.text.len(), 1);
    assert_eq!(page.text[0].id, 1);
    assert_eq!(page.text[0].rect, rect(40.0, 60.0, 555.0, 150.0));
    assert!(page.text[0].text.contains("armonía"), "{:?}", page.text[0]);
    assert!(page.text[0].text.contains("séptima"), "{:?}", page.text[0]);
}

#[test]
fn merging_in_either_order_keeps_the_text_in_reading_order() {
    let mut page = page();
    edit::merge_text_blocks(&mut page, 2, 1).unwrap();
    let merged = &page.text[0].text;
    assert!(merged.find("armonía") < merged.find("séptima"), "{merged}");
}

#[test]
fn merging_two_text_blocks_in_the_flow_leaves_one_item_where_the_first_was() {
    let mut page = page();
    page.flow = Some(vec![text_ref(1), text_ref(2)]);
    edit::merge_text_blocks(&mut page, 2, 1).unwrap();
    assert_eq!(page.flow, Some(vec![text_ref(1)]));
}

#[test]
fn a_text_block_cannot_merge_with_itself() {
    let mut page = page();
    let error = edit::merge_text_blocks(&mut page, 1, 1).unwrap_err();
    assert!(error.to_string().contains("itself"), "{error}");
    assert_eq!(page.text.len(), 2);
}

#[test]
fn splitting_a_text_block_keeps_every_word_on_one_side_or_the_other() {
    let mut page = page();
    let original = page.text[0].clone();

    edit::split_text_block(&mut page, 1, Axis::Horizontal, 78.0).unwrap();

    assert_eq!(page.text.len(), 3);
    let first = &page.text[0];
    let second = &page.text[1];
    assert_eq!(first.id, 1);
    assert_ne!(second.id, first.id);
    assert!(!first.text.is_empty());
    assert!(!second.text.is_empty());
    assert_eq!(
        format!("{} {}", first.text, second.text),
        original.text,
        "splitting must not change, drop or reorder a word"
    );
    assert_eq!(first.rect.union(&second.rect), original.rect);
    assert_eq!(first.rect.y1, 78.0);
    assert_eq!(second.rect.y0, 78.0);
}

#[test]
fn a_split_text_block_enters_the_flow_in_place() {
    let mut page = page();
    page.flow = Some(vec![text_ref(1), text_ref(2)]);

    edit::split_text_block(&mut page, 1, Axis::Vertical, 300.0).unwrap();

    let flow = page.flow.unwrap();
    assert_eq!(flow.len(), 3);
    assert_eq!(flow[0], text_ref(1));
    assert_eq!(flow[1], text_ref(page.text[1].id));
    assert_eq!(flow[2], text_ref(2));
}

#[test]
fn a_block_with_a_single_word_cannot_be_split() {
    let mut page = page();
    page.text[0].text = "Título".to_owned();

    let error = edit::split_text_block(&mut page, 1, Axis::Vertical, 300.0).unwrap_err();

    assert!(error.to_string().contains("two words"), "{error}");
    assert_eq!(page.text.len(), 2);
}

#[test]
fn a_cut_too_close_to_an_edge_is_refused() {
    let mut page = page();
    let error = edit::split_text_block(&mut page, 1, Axis::Horizontal, 61.0).unwrap_err();

    assert!(error.to_string().contains("edge"), "{error}");
    assert_eq!(page.text.len(), 2);
}

#[test]
fn splitting_a_region_gives_each_half_the_systems_it_holds() {
    let mut page = page();
    page.systems = vec![
        system(rect(40.0, 200.0, 400.0, 228.0)),
        system(rect(40.0, 260.0, 400.0, 288.0)),
    ];
    let mut whole = region(1, rect(40.0, 190.0, 400.0, 300.0), RegionKind::Score);
    whole.system_ids = vec![0, 1];
    page.regions = vec![whole];

    edit::split_region(&mut page, 1, Axis::Horizontal, 240.0).unwrap();

    assert_eq!(page.regions.len(), 2);
    assert_eq!(page.regions[0].id, 1);
    assert_eq!(page.regions[0].rect, rect(40.0, 190.0, 400.0, 240.0));
    assert_eq!(page.regions[0].system_ids, vec![0]);
    assert_eq!(page.regions[1].rect, rect(40.0, 240.0, 400.0, 300.0));
    assert_eq!(page.regions[1].system_ids, vec![1]);
    assert_ne!(page.regions[1].id, 1);
    assert_eq!(page.regions[1].source, RegionSource::Manual);
}

#[test]
fn a_split_region_enters_the_flow_in_geometric_order() {
    let mut page = page();
    page.regions = vec![region(
        4,
        rect(40.0, 200.0, 400.0, 300.0),
        RegionKind::Score,
    )];
    page.flow = Some(vec![text_ref(1), region_ref(4), text_ref(2)]);

    edit::split_region(&mut page, 4, Axis::Horizontal, 250.0).unwrap();

    let flow = page.flow.unwrap();
    assert_eq!(
        flow,
        vec![text_ref(1), region_ref(4), region_ref(5), text_ref(2)]
    );
}

#[test]
fn merging_two_regions_uses_the_union_and_keeps_one_id() {
    let mut page = page();
    page.systems = vec![
        system(rect(40.0, 200.0, 400.0, 228.0)),
        system(rect(40.0, 260.0, 400.0, 288.0)),
    ];
    let mut first = region(3, rect(40.0, 190.0, 400.0, 230.0), RegionKind::Score);
    first.system_ids = vec![0];
    let mut second = region(4, rect(40.0, 255.0, 400.0, 300.0), RegionKind::Score);
    second.system_ids = vec![1];
    page.regions = vec![first, second];
    page.flow = Some(vec![region_ref(3), region_ref(4), text_ref(1)]);

    let id = edit::merge_regions(&mut page, 4, 3).unwrap();

    assert_eq!(id, 3);
    assert_eq!(page.regions.len(), 1);
    assert_eq!(page.regions[0].rect, rect(40.0, 190.0, 400.0, 300.0));
    assert_eq!(page.regions[0].system_ids, vec![0, 1]);
    assert_eq!(page.regions[0].source, RegionSource::Edited);
    assert_eq!(page.flow, Some(vec![region_ref(3), text_ref(1)]));
}

#[test]
fn merging_a_score_with_a_figure_is_refused() {
    let mut page = page();
    page.regions = vec![
        region(1, rect(40.0, 190.0, 400.0, 230.0), RegionKind::Score),
        region(2, rect(40.0, 255.0, 400.0, 300.0), RegionKind::Figure),
    ];

    let error = edit::merge_regions(&mut page, 1, 2).unwrap_err();

    assert!(error.to_string().contains("kind"), "{error}");
    assert_eq!(page.regions.len(), 2);
}

#[test]
fn turning_a_region_into_text_releases_its_blocks_where_the_image_was() {
    let mut page = page();
    page.regions = vec![region(1, rect(40.0, 50.0, 555.0, 100.0), RegionKind::Score)];
    // Simulate detection: the region owns the first block.
    page.text = vec![page.text[1].clone()];
    page.absorbed = vec![text(
        1,
        rect(40.0, 60.0, 555.0, 96.0),
        "La armonía funcional explica el movimiento de las voces",
        BlockKind::Prose,
    )];
    page.absorbed_blocks = 1;
    page.flow = Some(vec![region_ref(1), text_ref(2)]);

    let released = edit::region_to_text(&mut page, 1).unwrap();

    assert_eq!(released, Some(1));
    assert!(page.regions.is_empty());
    assert!(page.absorbed.is_empty());
    assert_eq!(page.absorbed_blocks, 0);
    assert_eq!(page.text.len(), 2);
    assert_eq!(page.text[0].id, 1, "the released text keeps reading order");
    assert_eq!(page.flow, Some(vec![text_ref(1), text_ref(2)]));
}

#[test]
fn a_text_block_turned_into_a_figure_leaves_the_flow_as_an_image() {
    let mut page = page();
    page.flow = Some(vec![text_ref(1), text_ref(2)]);

    let id = edit::block_to_figure(&mut page, 1).unwrap();

    assert_eq!(page.regions.len(), 1);
    assert_eq!(page.regions[0].id, id);
    assert_eq!(page.regions[0].kind, RegionKind::Figure);
    assert_eq!(page.regions[0].rect, rect(40.0, 60.0, 555.0, 96.0));
    assert_eq!(page.regions[0].source, RegionSource::Manual);
    assert_eq!(page.text.len(), 1);
    assert_eq!(page.absorbed.len(), 1);
    assert_eq!(page.absorbed[0].id, 1);
    assert_eq!(page.flow, Some(vec![region_ref(id), text_ref(2)]));
}

#[test]
fn a_figure_turned_into_a_score_gives_back_the_text_it_only_brushed() {
    let mut page = page();
    // A block that meets the figure's right edge but sits outside it: a figure
    // owns everything it touches, a score only the blocks it actually holds.
    page.text = vec![text(
        1,
        rect(500.0, 60.0, 559.0, 96.0),
        "un pie que roza el borde",
        BlockKind::Caption,
    )];
    page.regions = vec![region(
        1,
        rect(40.0, 50.0, 520.0, 120.0),
        RegionKind::Figure,
    )];
    page.absorbed = vec![page.text[0].clone()];
    page.text.clear();
    page.absorbed_blocks = 1;

    edit::set_region_kind(&mut page, 1, RegionKind::Score).unwrap();

    assert_eq!(page.regions[0].kind, RegionKind::Score);
    assert_eq!(page.text.len(), 1);
    assert!(page.absorbed.is_empty());
}

#[test]
fn the_edits_survive_a_save_and_a_reopen() {
    let mut page = page();
    page.regions = vec![region(
        4,
        rect(40.0, 200.0, 400.0, 300.0),
        RegionKind::Score,
    )];
    page.flow = Some(vec![text_ref(1), region_ref(4), text_ref(2)]);
    edit::split_text_block(&mut page, 1, Axis::Horizontal, 78.0).unwrap();
    edit::split_region(&mut page, 4, Axis::Horizontal, 250.0).unwrap();
    let second = page.regions[1].id;
    edit::set_region_kind(&mut page, second, RegionKind::Figure).unwrap();
    let third = page.text[1].id;
    edit::block_to_figure(&mut page, third).unwrap();

    let project = Project {
        version: PROJECT_VERSION,
        doc: Document {
            source: "fixture.pdf".to_owned(),
            meta: Meta {
                title: "Synthetic".to_owned(),
                author: None,
            },
            pages: vec![page],
            chapters: Vec::new(),
        },
        settings: Settings::default(),
        ui: UiSettings::default(),
        series: None,
        translation: None,
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("book.score2ebook.json");
    project.save(&path).unwrap();

    let loaded = Project::load(&path).unwrap();

    assert_eq!(loaded.doc, project.doc);
}

#[test]
fn a_region_turned_into_text_leaves_no_image_in_the_epub() {
    let fixture = build_fixture(FixtureKind::WithChords);
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    let mut doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let page = &mut doc.pages[0];
    assert!(!page.regions.is_empty(), "fixture should detect a region");

    for id in page
        .regions
        .iter()
        .map(|region| region.id)
        .collect::<Vec<_>>()
    {
        edit::region_to_text(page, id).unwrap();
    }

    let crops = render_all(&pdf, &doc, &Options::default()).unwrap();
    let book = build_epub(&doc, &crops, "es").unwrap();
    let images = book
        .chapters
        .iter()
        .flat_map(|chapter| &chapter.items)
        .filter(|item| matches!(item, ChapterItem::Image { .. }))
        .count();
    assert_eq!(images, 0);
}

#[test]
fn merging_two_regions_renders_one_crop_from_the_union() {
    let fixture = build_fixture(FixtureKind::WithChords);
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    let mut doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let page = &mut doc.pages[0];
    assert_eq!(page.regions.len(), 1, "fixture should detect one region");
    let id = page.regions[0].id;
    let rect = page.regions[0].rect;
    let whole = render_page_crops(&pdf, page, &Options::default()).unwrap()[0].height();

    edit::split_region(page, id, Axis::Horizontal, (rect.y0 + rect.y1) / 2.0).unwrap();
    let halves = render_page_crops(&pdf, page, &Options::default()).unwrap();
    assert_eq!(halves.len(), 2);
    let tallest = halves.iter().map(|image| image.height()).max().unwrap();
    assert!(tallest < whole, "a half should not be the whole crop");

    let ids = [page.regions[0].id, page.regions[1].id];
    edit::merge_regions(page, ids[0], ids[1]).unwrap();
    let merged = render_page_crops(&pdf, page, &Options::default()).unwrap();

    assert_eq!(merged.len(), 1);
    assert!(
        merged[0].height() > tallest,
        "the union crop should be taller than either half: {} <= {tallest}",
        merged[0].height()
    );
}

#[test]
fn the_edit_ops_round_trip_through_the_json_the_client_sends() {
    let edits = [
        Edit::Merge {
            kind: ItemKind::Region,
            ids: [3, 4],
        },
        Edit::Merge {
            kind: ItemKind::Text,
            ids: [7, 8],
        },
        Edit::Split {
            kind: ItemKind::Text,
            id: 7,
            axis: Axis::Vertical,
            at: 120.5,
        },
        Edit::Region {
            id: 3,
            kind: Some(RegionKind::Figure),
        },
        Edit::Region { id: 3, kind: None },
        Edit::Figure { block: 7 },
        Edit::SetKind {
            block: 7,
            kind: BlockKind::Caption,
        },
        Edit::AddTranslation {
            rect: rect(40.0, 300.0, 320.0, 360.0),
            text: "<<traducción>> Ejemplo 3-31".to_owned(),
            kind: BlockKind::Caption,
            language: "en".to_owned(),
            after: Some(region_ref(3)),
        },
    ];
    for edit in edits {
        let json = serde_json::to_value(&edit).unwrap();
        let back: Edit = serde_json::from_value(json.clone()).unwrap();
        assert_eq!(back, edit, "{json}");
    }

    let text: Edit =
        serde_json::from_str(r#"{"op":"split","kind":"text","id":7,"axis":"horizontal","at":78}"#)
            .unwrap();
    assert_eq!(
        text,
        Edit::Split {
            kind: ItemKind::Text,
            id: 7,
            axis: Axis::Horizontal,
            at: 78.0
        }
    );
    let figure: Edit = serde_json::from_str(r#"{"op":"figure","block":7}"#).unwrap();
    assert_eq!(figure, Edit::Figure { block: 7 });

    let add: Edit = serde_json::from_str(
        r#"{
            "op": "add_translation",
            "rect": {"x0": 40, "y0": 300, "x1": 320, "y1": 360},
            "text": "<<traducción>> Ejemplo 3-31",
            "kind": "caption",
            "language": "en"
        }"#,
    )
    .unwrap();
    assert_eq!(
        add,
        Edit::AddTranslation {
            rect: rect(40.0, 300.0, 320.0, 360.0),
            text: "<<traducción>> Ejemplo 3-31".to_owned(),
            kind: BlockKind::Caption,
            language: "en".to_owned(),
            after: None,
        }
    );
    let with_after: Edit = serde_json::from_str(
        r#"{
            "op": "add_translation",
            "rect": {"x0": 40, "y0": 300, "x1": 320, "y1": 360},
            "text": "<<traducción>> Ejemplo 3-31",
            "kind": "caption",
            "language": "en",
            "after": {"kind": "region", "region": 3}
        }"#,
    )
    .unwrap();
    assert_eq!(
        with_after,
        Edit::AddTranslation {
            rect: rect(40.0, 300.0, 320.0, 360.0),
            text: "<<traducción>> Ejemplo 3-31".to_owned(),
            kind: BlockKind::Caption,
            language: "en".to_owned(),
            after: Some(region_ref(3)),
        }
    );
}

#[test]
fn applying_an_edit_reports_what_to_select() {
    let mut page = page();
    let focus = edit::apply(
        &mut page,
        &Edit::Merge {
            kind: ItemKind::Text,
            ids: [1, 2],
        },
    )
    .unwrap();
    assert_eq!(
        focus,
        Some(edit::ItemFocus {
            kind: ItemKind::Text,
            id: 1
        })
    );

    let focus = edit::apply(&mut page, &Edit::Figure { block: 1 }).unwrap();
    let region = page.regions[0].id;
    assert_eq!(
        focus,
        Some(edit::ItemFocus {
            kind: ItemKind::Region,
            id: region
        })
    );

    let focus = edit::apply(
        &mut page,
        &Edit::Region {
            id: region,
            kind: None,
        },
    )
    .unwrap();
    assert_eq!(
        focus,
        Some(edit::ItemFocus {
            kind: ItemKind::Text,
            id: 1
        })
    );
}

#[test]
fn a_block_changes_kind_and_keeps_its_place() {
    let mut page = page();
    page.flow = Some(vec![text_ref(1), text_ref(2)]);

    let focus = edit::apply(
        &mut page,
        &Edit::SetKind {
            block: 2,
            kind: BlockKind::Caption,
        },
    )
    .unwrap();

    assert_eq!(
        focus,
        Some(edit::ItemFocus {
            kind: ItemKind::Text,
            id: 2
        })
    );
    assert_eq!(page.text[1].kind, BlockKind::Caption);
    assert_eq!(page.flow, Some(vec![text_ref(1), text_ref(2)]));
}

#[test]
fn a_running_header_leaves_the_flow_without_rewriting_it() {
    let mut page = page();
    page.flow = Some(vec![text_ref(1), text_ref(2)]);

    edit::apply(
        &mut page,
        &Edit::SetKind {
            block: 1,
            kind: BlockKind::RunningHeader,
        },
    )
    .unwrap();

    let order: Vec<usize> = (0..page.text.len()).collect();
    let flow = score2ebook_core::textflow::resolve_flow(
        &page.text,
        &page.regions,
        &order,
        page.flow.as_deref(),
    );
    assert_eq!(flow, vec![score2ebook_core::textflow::FlowItem::Text { block: 1 }]);
}
