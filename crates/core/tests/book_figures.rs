use score2ebook_core::figures::{classify_book_captions, detect_book_figures};
use score2ebook_core::model::{
    BlockKind, Document, FindingKind, FlowRef, Rect, Region, RegionKind, TextBlock,
};
use score2ebook_core::pdf::{DrawingGroup, ImageRect, PdfDoc};
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_core::project::DetectionMode;
use score2ebook_core::raster::Raster;
use score2ebook_core::review::figure_candidates;
use score2ebook_core::textflow::{absorb_book, book_flow, resolve_flow, FlowItem};
use score2ebook_testkit::{build_fixture, FixtureKind};

fn detect(path: &std::path::Path, mode: DetectionMode) -> Document {
    let pdf = PdfDoc::open(path).unwrap();
    detect_pages(
        &pdf,
        &Options {
            detection_mode: mode,
            ..Options::default()
        },
        None,
    )
    .unwrap()
}

fn blank_raster(width: u32, height: u32) -> Raster {
    Raster {
        width,
        height,
        data: vec![255; width as usize * height as usize],
        dpi: 72.0,
        scale: 1.0,
        ink_threshold: 160,
    }
}

fn fill(raster: &mut Raster, rect: Rect) {
    for y in rect.y0 as u32..rect.y1 as u32 {
        for x in rect.x0 as u32..rect.x1 as u32 {
            raster.data[(y * raster.width + x) as usize] = 0;
        }
    }
}

fn group(rect: Rect) -> DrawingGroup {
    DrawingGroup {
        rect,
        items: 1,
        filled: true,
        stroked: false,
    }
}

fn block(id: u32, text: &str, kind: BlockKind, rect: Rect) -> TextBlock {
    TextBlock {
        id,
        rect,
        text: text.to_owned(),
        kind,
        translation: None,
    }
}

fn diagram_drawings() -> Vec<DrawingGroup> {
    let mut drawings = Vec::new();
    for y in [180.0, 290.0, 300.0, 410.0] {
        drawings.push(group(Rect::new(120.0, y, 470.0, y + 1.0)));
    }
    for x in [120.0, 470.0] {
        drawings.push(group(Rect::new(x, 180.0, x + 1.0, 290.0)));
        drawings.push(group(Rect::new(x, 300.0, x + 1.0, 410.0)));
    }
    drawings
}

fn position(flow: &[FlowItem], target: FlowItem) -> usize {
    flow.iter()
        .position(|item| *item == target)
        .unwrap_or_else(|| panic!("missing flow item {target:?}: {flow:?}"))
}

#[test]
fn vector_diagram_becomes_one_figure_with_labels_and_caption() {
    let fixture = build_fixture(FixtureKind::BookDiagram);
    let doc = detect(fixture.path(), DetectionMode::Book);
    let page = &doc.pages[0];

    let figures: Vec<&Region> = page
        .regions
        .iter()
        .filter(|region| region.kind == RegionKind::Figure)
        .collect();
    assert_eq!(figures.len(), 1, "{:?}", page.regions);
    let figure = figures[0];
    assert_eq!(
        figure.caption.as_deref(),
        Some("Figure 1.1 Synthetic block diagram")
    );
    assert!(page
        .regions
        .iter()
        .all(|region| region.kind != RegionKind::Score));
    assert!(page
        .findings
        .iter()
        .all(|finding| finding.kind != FindingKind::PossibleFigure));

    for label in ["Input", "Output", "Buffer", "Queue"] {
        let absorbed = page
            .absorbed
            .iter()
            .find(|block| block.text.contains(label))
            .unwrap_or_else(|| panic!("label {label:?} not absorbed: {:?}", page.absorbed));
        assert!(
            figure.rect.x0 <= absorbed.rect.x0
                && figure.rect.y0 <= absorbed.rect.y0
                && figure.rect.x1 >= absorbed.rect.x1
                && figure.rect.y1 >= absorbed.rect.y1,
            "label {label:?} lies outside the figure: {figure:?}"
        );
    }

    let caption = page
        .text
        .iter()
        .find(|block| block.text == "Figure 1.1 Synthetic block diagram")
        .unwrap_or_else(|| panic!("caption missing: {:?}", page.text));
    assert_eq!(caption.kind, BlockKind::Caption);
    let before = page
        .text
        .iter()
        .position(|block| block.text.starts_with("Introductory prose"))
        .unwrap();
    let after = page
        .text
        .iter()
        .position(|block| block.text.starts_with("Closing prose"))
        .unwrap();
    assert_ne!(before, after);
    assert!(page.text.iter().all(|block| block.kind != BlockKind::Code));

    let flow = page.flow.as_ref().unwrap_or_else(|| {
        panic!("book page flow was not stored");
    });
    let flow_ids: Vec<FlowRef> = flow.clone();
    assert!(flow_ids.contains(&FlowRef::Region { region: figure.id }));
    let order: Vec<usize> = (0..page.text.len()).collect();
    let resolved = resolve_flow(&page.text, &page.regions, &order, None);
    let before_item = FlowItem::Text { block: before };
    let caption_at = page
        .text
        .iter()
        .position(|block| block.id == caption.id)
        .unwrap();
    let after_item = FlowItem::Text { block: after };
    let figure_item = FlowItem::Figure {
        region: page
            .regions
            .iter()
            .position(|region| region.id == figure.id)
            .unwrap(),
    };
    assert!(position(&resolved, before_item) < position(&resolved, figure_item));
    assert!(
        position(&resolved, figure_item)
            < position(&resolved, FlowItem::Text { block: caption_at })
    );
    assert!(
        position(&resolved, FlowItem::Text { block: caption_at }) < position(&resolved, after_item)
    );
    assert_eq!(page.absorbed_blocks as usize, page.absorbed.len());
}

#[test]
fn embedded_photo_image_becomes_figure() {
    let fixture = build_fixture(FixtureKind::FullPagePhoto);
    let doc = detect(fixture.path(), DetectionMode::Book);
    let page = &doc.pages[0];
    let figures: Vec<&Region> = page
        .regions
        .iter()
        .filter(|region| region.kind == RegionKind::Figure)
        .collect();
    assert_eq!(figures.len(), 1, "{:?}", page.regions);
    let caption = page
        .text
        .iter()
        .find(|block| block.text == "Figura 1-1 Una foto")
        .expect("caption stays in text");
    assert_eq!(caption.kind, BlockKind::Caption);

    let photo = ImageRect {
        rect: Rect::new(100.0, 100.0, 400.0, 400.0),
        width_px: 300,
        height_px: 300,
    };
    let blocks = [block(
        1,
        "Figure 1.2 Synthetic photo",
        BlockKind::Prose,
        Rect::new(150.0, 410.0, 350.0, 424.0),
    )];
    let raster = blank_raster(500, 500);
    let figures = detect_book_figures(&raster, (500.0, 500.0), &blocks, &[photo], &[], false, 4);
    assert_eq!(figures.len(), 1, "{figures:?}");
    assert_eq!(figures[0].id, 4);
    assert_eq!(
        figures[0].caption.as_deref(),
        Some("Figure 1.2 Synthetic photo")
    );

    let tiny = ImageRect {
        rect: Rect::new(40.0, 40.0, 80.0, 60.0),
        width_px: 40,
        height_px: 20,
    };
    assert!(figure_candidates((595.0, 842.0), &[tiny], &[]).is_empty());
    let raster = blank_raster(595, 842);
    assert!(detect_book_figures(&raster, (595.0, 842.0), &[], &[tiny], &[], false, 1).is_empty());
}

#[test]
fn caption_inside_candidate_rect_is_trimmed_out_of_figure() {
    let photo = ImageRect {
        rect: Rect::new(100.0, 100.0, 400.0, 450.0),
        width_px: 300,
        height_px: 350,
    };
    let mut blocks = vec![
        block(
            1,
            "Figure 1.2 Synthetic photo",
            BlockKind::Prose,
            Rect::new(150.0, 400.0, 350.0, 414.0),
        ),
        block(
            2,
            "Body prose laid out over the lower white margin of the image placement.",
            BlockKind::Prose,
            Rect::new(110.0, 425.0, 390.0, 440.0),
        ),
    ];
    let raster = blank_raster(500, 500);
    let figures = detect_book_figures(&raster, (500.0, 500.0), &blocks, &[photo], &[], false, 4);
    assert_eq!(figures.len(), 1, "{figures:?}");
    assert!(
        figures[0].rect.y1 <= 400.0,
        "figure swallowed its caption: {:?}",
        figures[0].rect
    );
    assert_eq!(
        figures[0].caption.as_deref(),
        Some("Figure 1.2 Synthetic photo")
    );
    classify_book_captions(&mut blocks, &figures, (500.0, 500.0));
    let (kept, absorbed) = absorb_book(blocks, &figures);
    assert!(kept.iter().any(|block| block.kind == BlockKind::Caption));
    assert!(kept
        .iter()
        .any(|block| block.text.starts_with("Body prose laid out")));
    assert!(absorbed.is_empty(), "{absorbed:?}");
}

#[test]
fn ruled_table_is_not_a_figure() {
    let fixture = build_fixture(FixtureKind::BookProse);
    let doc = detect(fixture.path(), DetectionMode::Book);
    let page = &doc.pages[0];
    assert!(
        page.regions
            .iter()
            .all(|region| region.kind != RegionKind::Figure),
        "{:?}",
        page.regions
    );
    assert!(page.text.iter().any(|block| block.kind == BlockKind::Code));

    let mut raster = blank_raster(400, 400);
    let mut drawings = Vec::new();
    for y in [80.0, 150.0, 220.0, 298.0] {
        fill(&mut raster, Rect::new(40.0, y, 360.0, y + 2.0));
        drawings.push(group(Rect::new(40.0, y, 360.0, y + 2.0)));
    }
    for x in [40.0, 180.0, 358.0] {
        fill(&mut raster, Rect::new(x, 80.0, x + 2.0, 300.0));
        drawings.push(group(Rect::new(x, 80.0, x + 2.0, 300.0)));
    }
    let blocks = [
        block(
            1,
            "Name",
            BlockKind::Prose,
            Rect::new(48.0, 90.0, 100.0, 104.0),
        ),
        block(
            2,
            "Value",
            BlockKind::Prose,
            Rect::new(190.0, 90.0, 250.0, 104.0),
        ),
        block(
            3,
            "alpha",
            BlockKind::Prose,
            Rect::new(48.0, 160.0, 100.0, 174.0),
        ),
        block(
            4,
            "42",
            BlockKind::Prose,
            Rect::new(190.0, 160.0, 220.0, 174.0),
        ),
    ];
    assert!(
        detect_book_figures(&raster, (400.0, 400.0), &blocks, &[], &drawings, false, 1).is_empty()
    );

    let music = build_fixture(FixtureKind::VectorDiagram);
    let doc = detect(music.path(), DetectionMode::Music);
    let findings: Vec<_> = doc.pages[0]
        .findings
        .iter()
        .filter(|finding| finding.kind == FindingKind::PossibleFigure)
        .collect();
    assert_eq!(findings.len(), 1, "{:?}", doc.pages[0].findings);
    assert_eq!(findings[0].detail, "1 figure candidate(s)");
    assert!(doc.pages[0]
        .regions
        .iter()
        .all(|region| region.kind != RegionKind::Figure));
}

#[test]
fn code_listing_is_not_a_figure() {
    let fixture = build_fixture(FixtureKind::BookProse);
    let doc = detect(fixture.path(), DetectionMode::Book);
    let page = &doc.pages[0];
    assert!(page
        .regions
        .iter()
        .all(|region| region.kind != RegionKind::Figure));
    assert!(page
        .text
        .iter()
        .any(|block| block.kind == BlockKind::Code && block.text.contains("return value")));

    let mut raster = blank_raster(400, 400);
    fill(&mut raster, Rect::new(40.0, 80.0, 360.0, 300.0));
    let background = vec![DrawingGroup {
        rect: Rect::new(40.0, 80.0, 360.0, 300.0),
        items: 4,
        filled: true,
        stroked: false,
    }];
    let blocks = [block(
        1,
        "if (ready) {\n    run();\n}",
        BlockKind::Code,
        Rect::new(50.0, 90.0, 350.0, 290.0),
    )];
    assert!(
        detect_book_figures(&raster, (400.0, 400.0), &blocks, &[], &background, false, 1)
            .is_empty()
    );
}

#[test]
fn text_panel_and_background_box_are_not_figures() {
    let fixture = build_fixture(FixtureKind::FigurePanel);
    let doc = detect(fixture.path(), DetectionMode::Book);
    assert!(doc.pages[0]
        .regions
        .iter()
        .all(|region| region.kind != RegionKind::Figure));

    let mut raster = blank_raster(400, 400);
    fill(&mut raster, Rect::new(60.0, 100.0, 340.0, 300.0));
    let background = vec![DrawingGroup {
        rect: Rect::new(60.0, 100.0, 340.0, 300.0),
        items: 4,
        filled: true,
        stroked: true,
    }];
    let blocks = [block(
        1,
        "Inside panel",
        BlockKind::Prose,
        Rect::new(80.0, 120.0, 160.0, 134.0),
    )];
    assert!(
        detect_book_figures(&raster, (400.0, 400.0), &blocks, &[], &background, false, 1)
            .is_empty()
    );
}

#[test]
fn table_captions_are_not_attached_to_figures() {
    let mut raster = blank_raster(595, 842);
    let drawings = diagram_drawings();
    for drawing in &drawings {
        if drawing.rect.width() > 10.0 {
            fill(&mut raster, drawing.rect);
        }
    }
    let mut blocks = vec![
        block(
            1,
            "Input",
            BlockKind::Prose,
            Rect::new(150.0, 240.0, 190.0, 254.0),
        ),
        block(
            2,
            "Table 1.1 Summary of values",
            BlockKind::Prose,
            Rect::new(140.0, 425.0, 330.0, 439.0),
        ),
    ];
    let regions = detect_book_figures(&raster, (595.0, 842.0), &blocks, &[], &drawings, false, 3);
    assert_eq!(regions.len(), 1, "{regions:?}");
    assert_eq!(regions[0].id, 3);
    assert_eq!(regions[0].caption, None);
    classify_book_captions(&mut blocks, &regions, (595.0, 842.0));
    assert_eq!(blocks[1].kind, BlockKind::Caption);
}

#[test]
fn side_caption_and_nearby_label_expand_and_flow_after_figure() {
    let raster = blank_raster(595, 842);
    let drawings = diagram_drawings();
    let mut blocks = vec![
        block(
            1,
            "CPU chip",
            BlockKind::Prose,
            Rect::new(130.0, 170.0, 170.0, 177.0),
        ),
        block(
            2,
            "Figure 1.2 Synthetic diagram",
            BlockKind::Prose,
            Rect::new(20.0, 180.0, 110.0, 212.0),
        ),
        block(
            3,
            "Label",
            BlockKind::Prose,
            Rect::new(150.0, 240.0, 190.0, 254.0),
        ),
        block(
            4,
            "Introductory prose",
            BlockKind::Prose,
            Rect::new(20.0, 100.0, 500.0, 114.0),
        ),
    ];
    let regions = detect_book_figures(
        &raster,
        (595.0, 842.0),
        &blocks,
        &[],
        &drawings,
        false,
        2,
    );
    assert_eq!(regions.len(), 1, "{regions:?}");
    assert_eq!(regions[0].id, 2);
    assert_eq!(
        regions[0].caption.as_deref(),
        Some("Figure 1.2 Synthetic diagram")
    );
    assert!(
        regions[0].rect.y0 <= 170.0,
        "nearby label was not included: {:?}",
        regions[0].rect
    );

    classify_book_captions(&mut blocks, &regions, (595.0, 842.0));
    let caption = blocks.iter().position(|b| b.id == 2).unwrap();
    assert_eq!(blocks[caption].kind, BlockKind::Caption);
    let label = blocks.iter().position(|b| b.id == 1).unwrap();
    assert_ne!(blocks[label].kind, BlockKind::Caption);

    let (kept, dropped) = absorb_book(blocks, &regions);
    assert!(kept.iter().any(|b| b.id == 2));
    assert!(dropped.iter().any(|b| b.id == 1));
    assert!(dropped.iter().any(|b| b.id == 3));

    let caption_index = kept.iter().position(|b| b.id == 2).unwrap();
    let order: Vec<usize> = (0..kept.len()).collect();
    let flow = book_flow(&kept, &order, &regions);
    let region_at = flow
        .iter()
        .position(|item| *item == FlowItem::Figure { region: 0 })
        .unwrap();
    assert_eq!(
        flow[region_at + 1],
        FlowItem::Text {
            block: caption_index
        }
    );
}

#[test]
fn absorb_book_and_flow_keep_captions_around_figures() {
    let figure = Region {
        id: 1,
        kind: RegionKind::Figure,
        rect: Rect::new(100.0, 180.0, 400.0, 360.0),
        system_ids: Vec::new(),
        caption: Some("Figure 1.1 Synthetic".to_owned()),
        source: score2ebook_core::model::RegionSource::Auto,
        angle_deg: None,
        math: None,
    };
    let blocks = vec![
        block(
            1,
            "Prose above",
            BlockKind::Prose,
            Rect::new(40.0, 100.0, 550.0, 114.0),
        ),
        block(
            2,
            "Label",
            BlockKind::Prose,
            Rect::new(170.0, 240.0, 230.0, 254.0),
        ),
        block(
            3,
            "Figure 1.1 Synthetic",
            BlockKind::Caption,
            Rect::new(180.0, 370.0, 320.0, 384.0),
        ),
        block(
            4,
            "Prose below",
            BlockKind::Prose,
            Rect::new(40.0, 420.0, 550.0, 434.0),
        ),
    ];
    let (kept, dropped) = absorb_book(blocks, std::slice::from_ref(&figure));
    assert_eq!(dropped.len(), 1);
    assert_eq!(dropped[0].text, "Label");
    assert!(kept.iter().any(|block| block.kind == BlockKind::Caption));

    let order: Vec<usize> = (0..kept.len()).collect();
    let flow = book_flow(&kept, &order, std::slice::from_ref(&figure));
    let above = kept.iter().position(|b| b.text == "Prose above").unwrap();
    let caption = kept
        .iter()
        .position(|b| b.kind == BlockKind::Caption)
        .unwrap();
    let below = kept.iter().position(|b| b.text == "Prose below").unwrap();
    assert_eq!(
        flow,
        vec![
            FlowItem::Text { block: above },
            FlowItem::Figure { region: 0 },
            FlowItem::Text { block: caption },
            FlowItem::Text { block: below },
        ]
    );
}

#[test]
fn music_figure_finding_behaviour_is_unchanged() {
    for kind in [FixtureKind::VectorDiagram, FixtureKind::FullPagePhoto] {
        let fixture = build_fixture(kind);
        let doc = detect(fixture.path(), DetectionMode::Music);
        let page = &doc.pages[0];
        let findings: Vec<_> = page
            .findings
            .iter()
            .filter(|finding| finding.kind == FindingKind::PossibleFigure)
            .collect();
        assert_eq!(findings.len(), 1, "{kind:?}: {:?}", page.findings);
        assert_eq!(findings[0].detail, "1 figure candidate(s)");
        assert!(page
            .regions
            .iter()
            .all(|region| region.kind != RegionKind::Figure));
    }
}

#[test]
fn label_overlapping_the_candidate_edge_expands_the_figure() {
    let raster = blank_raster(595, 842);
    let drawings = diagram_drawings();
    let blocks = [
        block(
            1,
            "Input",
            BlockKind::Prose,
            Rect::new(150.0, 240.0, 190.0, 254.0),
        ),
        block(
            2,
            "User types hello",
            BlockKind::Prose,
            Rect::new(200.0, 400.0, 260.0, 420.0),
        ),
    ];
    let regions = detect_book_figures(&raster, (595.0, 842.0), &blocks, &[], &drawings, false, 1);
    assert_eq!(regions.len(), 1, "{regions:?}");
    assert!(
        regions[0].rect.y1 >= 420.0,
        "boundary label was not included: {:?}",
        regions[0].rect
    );
}
