//! Book-mode structural edits keep formula crops and captions coherent.

use score2ebook_core::edit::{self, Edit};
use score2ebook_core::model::*;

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
        math: (kind == RegionKind::Formula).then_some(MathInfo {
            display: true,
            latex: None,
        }),
    }
}

fn page(text: Vec<TextBlock>, regions: Vec<Region>, absorbed: Vec<TextBlock>) -> Page {
    Page {
        index: 0,
        size: (612.0, 792.0),
        kind: PageKind::Vector,
        columns: vec![rect(40.0, 40.0, 560.0, 760.0)],
        absorbed_blocks: absorbed.len() as u32,
        text,
        absorbed,
        regions,
        systems: Vec::new(),
        skew_deg: 0.0,
        findings: Vec::new(),
        review: ReviewStatus::Pending,
        flow: None,
        translation: None,
        text_repair: None,
    }
}

fn ids(blocks: &[TextBlock]) -> Vec<u32> {
    let mut ids: Vec<u32> = blocks.iter().map(|block| block.id).collect();
    ids.sort_unstable();
    ids
}

#[test]
fn removing_a_formula_in_book_mode_keeps_the_other_formulas_glyphs_absorbed() {
    let mut page = page(
        vec![
            text(1, rect(40.0, 20.0, 560.0, 35.0), "Body text", BlockKind::Prose),
            text(4, rect(40.0, 102.0, 160.0, 112.0), "Figure 1", BlockKind::Caption),
            // Straddles the figure's right edge; only its centre counts in book mode.
            text(6, rect(280.0, 130.0, 360.0, 140.0), "Edge label", BlockKind::Prose),
        ],
        vec![
            region(1, rect(40.0, 40.0, 200.0, 60.0), RegionKind::Formula),
            region(2, rect(300.0, 40.0, 500.0, 60.0), RegionKind::Formula),
            region(3, rect(40.0, 100.0, 300.0, 200.0), RegionKind::Figure),
        ],
        vec![
            text(2, rect(45.0, 42.0, 150.0, 58.0), "= x +", BlockKind::Prose),
            text(3, rect(305.0, 42.0, 400.0, 58.0), "= y +", BlockKind::Prose),
            text(5, rect(100.0, 130.0, 200.0, 140.0), "Diagram label", BlockKind::Prose),
        ],
    );
    page.flow = Some(vec![
        FlowRef::Text { block: 1 },
        FlowRef::Region { region: 1 },
        FlowRef::Region { region: 2 },
        FlowRef::Region { region: 3 },
        FlowRef::Text { block: 4 },
        FlowRef::Text { block: 6 },
    ]);

    edit::apply_for(
        &mut page,
        &Edit::Region {
            id: 1,
            kind: None,
        },
        true,
    )
    .unwrap();

    assert_eq!(
        page.regions.iter().map(|region| region.id).collect::<Vec<_>>(),
        vec![2, 3]
    );
    assert_eq!(ids(&page.text), vec![1, 2, 4, 6], "only region 1 releases its glyphs, and captions stay text");
    assert_eq!(page.text.iter().find(|block| block.id == 4).unwrap().kind, BlockKind::Caption);
    assert_eq!(ids(&page.absorbed), vec![3, 5]);
    assert_eq!(page.absorbed_blocks, 2);
}

#[test]
fn book_reabsorb_absorbs_text_whose_centre_falls_inside_a_formula_or_figure() {
    let mut page = page(
        vec![
            text(1, rect(40.0, 20.0, 560.0, 35.0), "Body text", BlockKind::Prose),
            text(2, rect(60.0, 70.0, 120.0, 90.0), "numerator", BlockKind::Prose),
            text(3, rect(60.0, 110.0, 120.0, 130.0), "denominator", BlockKind::Prose),
            text(4, rect(40.0, 142.0, 160.0, 152.0), "Figure 1", BlockKind::Caption),
            text(5, rect(100.0, 180.0, 200.0, 190.0), "Diagram label", BlockKind::Prose),
            text(6, rect(280.0, 180.0, 360.0, 190.0), "Edge label", BlockKind::Prose),
        ],
        vec![
            region(1, rect(50.0, 60.0, 200.0, 140.0), RegionKind::Formula),
            region(2, rect(40.0, 145.0, 300.0, 220.0), RegionKind::Figure),
        ],
        vec![
            text(7, rect(150.0, 72.0, 190.0, 88.0), "=", BlockKind::Prose),
        ],
    );
    page.flow = Some(vec![
        FlowRef::Text { block: 1 },
        FlowRef::Region { region: 1 },
        FlowRef::Region { region: 2 },
        FlowRef::Text { block: 4 },
        FlowRef::Text { block: 6 },
    ]);

    edit::apply_for(
        &mut page,
        &Edit::Region {
            id: 1,
            kind: Some(RegionKind::Formula),
        },
        true,
    )
    .unwrap();

    assert_eq!(ids(&page.text), vec![1, 4, 6], "formula and figure own centred text; caption stays");
    assert_eq!(ids(&page.absorbed), vec![2, 3, 5, 7]);
    assert_eq!(page.absorbed_blocks, 4);
}
