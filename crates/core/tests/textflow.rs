mod common;

use std::path::Path;

use score2ebook_core::columns::detect_columns;
use score2ebook_core::model::{
    BlockKind, FlowRef, Rect, Region, RegionKind, RegionSource, TextBlock,
};
use score2ebook_core::pdf::{PdfDoc, Word, WordStyle};
use score2ebook_core::raster::page_raster;
use score2ebook_core::regions::{attach_captions, build_regions};
use score2ebook_core::staves::find_staves;
use score2ebook_core::systems::group_systems;
use score2ebook_core::textflow::{
    absorb, anchor_figures, build_blocks, order, resolve_flow, FlowItem,
};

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
    blocks = absorb(blocks, &regions).0;

    Page {
        blocks,
        regions,
        columns,
    }
}

fn word(text: &str, x0: f32, x1: f32, y0: f32, y1: f32) -> Word {
    Word {
        text: text.to_owned(),
        rect: Rect::new(x0, y0, x1, y1),
        style: WordStyle::default(),
    }
}

fn body(y0: f32) -> Vec<Word> {
    vec![
        word("musica", 40.0, 70.0, y0, y0 + 9.0),
        word("teoria", 72.0, 102.0, y0, y0 + 9.0),
        word("armonia", 104.0, 140.0, y0, y0 + 9.0),
    ]
}

fn long_body(y0: f32) -> Vec<Word> {
    let mut words = Vec::new();
    let mut x = 40.0;
    for token in [
        "musica",
        "teoria",
        "armonia",
        "escalas",
        "acordes",
        "intervalos",
        "cadencia",
        "modulacion",
        "ritmo",
        "compas",
        "melodia",
        "improvisacion",
        "progresion",
        "tonalidad",
        "semitono",
    ] {
        let width = token.chars().count() as f32 * 5.5;
        words.push(word(token, x, x + width - 1.5, y0, y0 + 9.0));
        x += width;
    }
    words
}

fn long_body_tall(y0: f32) -> Vec<Word> {
    long_body_with_height(y0, 12.0)
}

fn long_body_with_height(y0: f32, height: f32) -> Vec<Word> {
    let mut words = long_body(y0);
    for word in &mut words {
        word.rect.y1 = word.rect.y0 + height;
    }
    words
}

fn title_line(words: &[&str], y0: f32, height: f32) -> Vec<Word> {
    line_of(words, y0, height)
}

fn spaced(text: &str, x: f32, y0: f32, height: f32) -> Vec<Word> {
    let mut words = Vec::new();
    let mut x = x;
    for ch in text.chars() {
        if ch == ' ' {
            x += 6.0;
            continue;
        }
        words.push(word(&ch.to_string(), x, x + 4.0, y0, y0 + height));
        x += 5.2;
    }
    words
}

#[test]
fn a_large_letter_spaced_heading_is_one_heading_with_words() {
    let mut words = spaced("CAPITULO UNO", 40.0, 40.0, 22.0);
    words.extend(body(100.0));
    words.extend(body(120.0));

    let blocks = build_blocks(words, (595.0, 842.0));
    let headings: Vec<_> = blocks
        .iter()
        .filter(|block| block.kind == BlockKind::Heading)
        .collect();
    assert_eq!(headings.len(), 1);
    assert_eq!(headings[0].text, "CAPÍTULO UNO");
}

#[test]
fn a_two_letter_cluster_does_not_break_the_rebuild() {
    let mut words = Vec::new();
    let mut x = 40.0;
    for token in [
        "C", "A", "P", "I", "T", "U", "L", "O", " ", "C", "U", "AT", "R", "O",
    ] {
        if token == " " {
            x += 6.0;
            continue;
        }
        let width = token.chars().count() as f32 * 5.2 - 1.2;
        words.push(word(token, x, x + width, 40.0, 62.0));
        x += width + 1.2;
    }
    words.extend(body(100.0));
    words.extend(body(120.0));

    let blocks = build_blocks(words, (595.0, 842.0));
    let heading = blocks
        .iter()
        .find(|block| block.kind == BlockKind::Heading)
        .expect("a heading");
    assert_eq!(heading.text, "CAPÍTULO CUATRO");
}

#[test]
fn a_small_page_top_caps_line_is_a_running_header() {
    let mut words = spaced("CAPITULO", 40.0, 20.0, 9.0);
    words.extend(body(100.0));
    words.extend(body(120.0));

    let blocks = build_blocks(words, (595.0, 842.0));
    let header = blocks
        .iter()
        .find(|block| block.kind == BlockKind::RunningHeader)
        .expect("a running header");
    assert_eq!(header.text, "C A P I T U L O");
    assert!(blocks.iter().all(|block| block.kind != BlockKind::Heading));
}

#[test]
fn an_ocr_small_caps_chapter_label_is_a_heading() {
    let mut words = line_of(&["CarítuLO", "DocE"], 40.0, 16.2);
    words.extend(long_body_tall(100.0));
    words.extend(long_body_tall(120.0));

    let blocks = build_blocks(words, (612.0, 792.0));
    let heading = blocks
        .iter()
        .find(|block| block.kind == BlockKind::Heading)
        .expect("the scanned chapter label is a heading");
    assert_eq!(heading.text, "CAPÍTULO DOCE");
}

#[test]
fn a_body_sized_top_line_with_a_chapter_label_stays_a_running_header() {
    let mut words = spaced("CAPITULO", 40.0, 20.0, 9.0);
    words.extend(long_body_tall(100.0));
    words.extend(long_body_tall(120.0));

    let blocks = build_blocks(words, (612.0, 792.0));
    assert!(blocks.iter().all(|block| block.kind != BlockKind::Heading));
    assert!(blocks
        .iter()
        .any(|block| block.kind == BlockKind::RunningHeader));
}

#[test]
fn a_title_wrapped_to_two_large_lines_is_still_a_heading() {
    let mut words = spaced("CAPITULO", 40.0, 40.0, 22.0);
    words.extend(spaced("UNO", 40.0, 66.0, 22.0));
    words.extend(body(110.0));
    words.extend(body(130.0));

    let blocks = build_blocks(words, (595.0, 842.0));
    assert!(blocks.iter().any(|block| block.kind == BlockKind::Heading));
}

#[test]
fn a_leading_e_artifact_becomes_el() {
    let mut words = line_of(&["E!", "modo", "eólico"], 40.0, 12.0);
    words.extend(long_body(70.0));

    let blocks = build_blocks(words, (612.0, 792.0));
    assert!(
        blocks
            .iter()
            .any(|block| block.text.starts_with("El modo eólico")),
        "{blocks:?}"
    );
}

#[test]
fn a_trailing_ocr_separator_is_dropped_from_a_heading() {
    let mut words = line_of(&["CAPÍTULO", "TRES", "="], 40.0, 22.0);
    words.extend(body(100.0));
    words.extend(body(120.0));

    let blocks = build_blocks(words, (612.0, 792.0));
    let heading = blocks
        .iter()
        .find(|block| block.kind == BlockKind::Heading)
        .expect("the chapter heading");
    assert_eq!(heading.text, "CAPÍTULO TRES");
}

#[test]
fn a_title_line_followed_by_body_is_a_heading() {
    let mut words = spaced("CAPITULO", 40.0, 40.0, 22.0);
    words.extend(body(66.0));
    words.extend(body(86.0));

    let blocks = build_blocks(words, (595.0, 842.0));
    assert!(blocks.iter().any(|block| block.kind == BlockKind::Heading));
    assert!(blocks.iter().any(|block| block.kind == BlockKind::Prose));
}

#[test]
fn a_title_line_does_not_merge_with_the_body_below() {
    let mut words = title_line(&["Cómo", "practicar", "las", "escalas"], 40.0, 27.5);
    words.extend(long_body_tall(70.0));
    words.extend(long_body_tall(86.0));

    let blocks = build_blocks(words, (612.0, 792.0));
    let subtitle = blocks
        .iter()
        .find(|block| block.text == "Cómo practicar las escalas")
        .expect("the subtitle kept its own block");
    assert_eq!(subtitle.kind, BlockKind::Subheading);
    assert!(blocks
        .iter()
        .any(|block| block.kind == BlockKind::Prose && block.text.starts_with("musica")));
}

#[test]
fn a_title_that_starts_with_punctuation_is_a_subheading() {
    let mut words = title_line(&["¡Practica!", "¡Practica!", "¡Practica!"], 40.0, 25.2);
    words.extend(long_body_tall(120.0));

    let blocks = build_blocks(words, (612.0, 792.0));
    let subtitle = blocks
        .iter()
        .find(|block| block.text.starts_with("¡Practica!"))
        .expect("the subtitle");
    assert_eq!(subtitle.kind, BlockKind::Subheading);
}

#[test]
fn a_title_line_stays_apart_from_a_large_body() {
    let mut words = title_line(&["Cómo", "practicar", "las", "escalas"], 40.0, 27.5);
    words.extend(long_body_with_height(70.0, 17.5));
    words.extend(long_body_with_height(88.0, 17.5));

    let blocks = build_blocks(words, (612.0, 792.0));
    let subtitle = blocks
        .iter()
        .find(|block| block.text == "Cómo practicar las escalas")
        .expect("the subtitle kept its own block");
    assert_eq!(subtitle.kind, BlockKind::Subheading);
}

#[test]
fn a_drop_cap_does_not_make_the_body_line_a_title() {
    let mut words = title_line(&["Cómo", "practicar", "las", "escalas"], 40.0, 27.5);
    words.extend(long_body(70.0));
    words.push(word("A", 20.0, 38.0, 70.0, 138.0));
    words.extend(long_body(84.0));

    let blocks = build_blocks(words, (612.0, 792.0));
    let subtitle = blocks
        .iter()
        .find(|block| block.text == "Cómo practicar las escalas")
        .expect("the subtitle kept its own block");
    assert_eq!(subtitle.kind, BlockKind::Subheading);
}

#[test]
fn a_drop_cap_does_not_make_the_body_a_title() {
    let mut words = title_line(&["Cómo", "practicar", "las", "escalas"], 40.0, 27.5);
    words.push(word("A", 20.0, 38.0, 70.0, 138.0));
    words.extend(long_body_with_height(70.0, 12.0));
    words.extend(long_body_with_height(86.0, 12.0));

    let blocks = build_blocks(words, (612.0, 792.0));
    let subtitle = blocks
        .iter()
        .find(|block| block.text == "Cómo practicar las escalas")
        .expect("the subtitle kept its own block");
    assert_eq!(subtitle.kind, BlockKind::Subheading);
    assert!(blocks.iter().any(|block| block.text.starts_with("Amusica")));
}

#[test]
fn a_drop_cap_joins_the_first_word_of_its_line() {
    // The real page: the cap is left of "os", but "acordes" starts a few points
    // higher because it has ascenders. The cap belongs to the leftmost word.
    let mut words = vec![
        word("L", 70.0, 78.0, 70.4, 102.6),
        word("os", 81.1, 90.7, 83.5, 88.8),
        word("acordes", 94.1, 129.1, 81.1, 88.8),
        word("básicos", 132.0, 160.0, 81.1, 88.8),
        word("de", 163.0, 172.0, 81.1, 88.8),
        word("la", 175.0, 182.0, 81.1, 88.8),
        word("armonía", 185.0, 220.0, 81.1, 88.8),
    ];
    words.extend(line_of(
        &["del", "jazz", "provienen", "de", "la", "escala"],
        95.0,
        7.7,
    ));

    let blocks = build_blocks(words, (595.0, 842.0));
    assert!(
        blocks
            .iter()
            .any(|block| block.text.starts_with("Los acordes básicos")),
        "{:?}",
        blocks.iter().map(|block| &block.text).collect::<Vec<_>>()
    );
}

fn line_of(tokens: &[&str], y0: f32, height: f32) -> Vec<Word> {
    let mut words = Vec::new();
    let mut x = 40.0;
    for token in tokens {
        let width = token.chars().count() as f32 * 4.0;
        words.push(word(token, x, x + width, y0, y0 + height));
        x += width + 4.0;
    }
    words
}

#[test]
fn a_mixed_case_chapter_label_is_a_heading() {
    let mut words = line_of(
        &["CAPÍTULO", "SIETE", "Las", "escalas", "bebop"],
        40.0,
        22.0,
    );
    words.extend(body(100.0));
    words.extend(body(120.0));

    let blocks = build_blocks(words, (595.0, 842.0));
    let heading = blocks
        .iter()
        .find(|block| block.kind == BlockKind::Heading)
        .expect("the chapter label is a heading");
    assert!(heading.text.starts_with("CAPÍTULO SIETE"));
}

#[test]
fn a_large_mixed_case_section_title_stays_prose() {
    let mut words = line_of(
        &["El", "modo", "frigio", "y", "el", "acorde", "de", "susb9"],
        40.0,
        22.0,
    );
    words.extend(body(100.0));
    words.extend(body(120.0));

    let blocks = build_blocks(words, (595.0, 842.0));
    assert!(blocks.iter().all(|block| block.kind != BlockKind::Heading));
    assert!(blocks.iter().any(|block| block.text.starts_with("El modo")));
}

#[test]
fn caps_body_below_the_header_band_stays_prose() {
    let mut words = vec![word("IMPORTANTE", 40.0, 90.0, 60.0, 69.0)];
    words.extend(body(100.0));

    let blocks = build_blocks(words, (595.0, 842.0));
    assert!(blocks
        .iter()
        .any(|block| block.text == "IMPORTANTE" && block.kind == BlockKind::Prose));
}

fn page_citing_example() -> Page {
    let f = common::build_fixture(common::FixtureKind::ExampleCiting);
    page_of(f.path())
}

#[test]
fn absorb_returns_the_blocks_that_left_the_text_flow() {
    let region = Region {
        id: 1,
        kind: RegionKind::Score,
        rect: Rect::new(40.0, 40.0, 300.0, 100.0),
        system_ids: vec![],
        caption: None,
        source: RegionSource::Auto,
        angle_deg: None,
        math: None,
    };
    let blocks = vec![
        TextBlock {
            id: 0,
            rect: Rect::new(50.0, 50.0, 100.0, 60.0),
            text: "G-7".to_owned(),
            kind: BlockKind::Prose,
            translation: None,
        },
        TextBlock {
            id: 0,
            rect: Rect::new(50.0, 200.0, 100.0, 210.0),
            text: "prose".to_owned(),
            kind: BlockKind::Prose,
            translation: None,
        },
    ];

    let (kept, dropped) = absorb(blocks, &[region]);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].text, "prose");
    assert_eq!(dropped.len(), 1);
    assert_eq!(dropped[0].text, "G-7");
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
fn a_single_caption_in_the_margin_does_not_lead_the_page() {
    let columns = vec![
        Rect::new(40.0, 0.0, 280.0, 800.0),
        Rect::new(300.0, 0.0, 560.0, 800.0),
    ];
    let blocks = vec![
        TextBlock {
            id: 0,
            rect: Rect::new(30.0, 400.0, 120.0, 414.0),
            text: "Ejemplo 1-1".to_owned(),
            kind: BlockKind::Caption,
            translation: None,
        },
        TextBlock {
            id: 0,
            rect: Rect::new(310.0, 100.0, 550.0, 114.0),
            text: "heading".to_owned(),
            kind: BlockKind::Heading,
            translation: None,
        },
        TextBlock {
            id: 0,
            rect: Rect::new(310.0, 140.0, 550.0, 154.0),
            text: "body".to_owned(),
            kind: BlockKind::Prose,
            translation: None,
        },
    ];

    let order = order(&blocks, &columns);
    assert_eq!(order, vec![1, 2, 0], "{:?}", order);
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
fn an_uncited_caption_appears_once() {
    let fixture = common::build_fixture(common::FixtureKind::WithCaption);
    let page = page_of(fixture.path());
    let order: Vec<usize> = (0..page.blocks.len()).collect();
    let flow = anchor_figures(&page.blocks, &order, &page.regions);

    let captions: Vec<_> = flow
        .iter()
        .filter(|item| match item {
            FlowItem::Text { block } => page.blocks[*block].text.trim() == "Ejemplo 3-31",
            FlowItem::Figure { .. } => false,
        })
        .collect();
    assert_eq!(captions.len(), 1, "caption emitted twice: {flow:?}");
}

#[test]
fn a_figure_absorbs_every_block_it_touches() {
    let blocks = vec![
        TextBlock {
            id: 0,
            rect: Rect::new(10.0, 10.0, 60.0, 20.0),
            text: "Ejemplo 9-9".to_owned(),
            kind: BlockKind::Caption,
            translation: None,
        },
        TextBlock {
            id: 0,
            rect: Rect::new(10.0, 30.0, 60.0, 40.0),
            text: "prosa".to_owned(),
            kind: BlockKind::Prose,
            translation: None,
        },
    ];
    let figure = Region {
        id: 1,
        kind: RegionKind::Figure,
        rect: Rect::new(0.0, 0.0, 80.0, 80.0),
        system_ids: Vec::new(),
        caption: None,
        source: RegionSource::Auto,
        angle_deg: None,
        math: None,
    };

    let (kept, dropped) = absorb(blocks, &[figure]);
    assert!(kept.is_empty(), "figure left text behind: {kept:?}");
    assert_eq!(dropped.len(), 2);
}

#[test]
fn a_score_region_keeps_its_caption_as_text() {
    let blocks = vec![TextBlock {
        id: 0,
        rect: Rect::new(10.0, 10.0, 60.0, 20.0),
        text: "Ejemplo 9-9".to_owned(),
        kind: BlockKind::Caption,
        translation: None,
    }];
    let score = Region {
        id: 1,
        kind: RegionKind::Score,
        rect: Rect::new(0.0, 0.0, 80.0, 80.0),
        system_ids: vec![0],
        caption: None,
        source: RegionSource::Auto,
        angle_deg: None,
        math: None,
    };

    let (kept, dropped) = absorb(blocks, &[score]);
    assert_eq!(kept.len(), 1);
    assert!(dropped.is_empty());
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

#[test]
fn bullet_lines_become_list_items_without_their_marker() {
    let words = vec![
        word("\u{2022}escalas", 40.0, 90.0, 100.0, 109.0),
        word("\u{25d7}acordes", 40.0, 92.0, 112.0, 121.0),
        word("texto normal", 40.0, 110.0, 124.0, 133.0),
    ];
    let blocks = build_blocks(words, (595.0, 842.0));
    let items: Vec<_> = blocks
        .iter()
        .filter(|block| block.kind == BlockKind::ListItem)
        .map(|block| block.text.as_str())
        .collect();
    assert_eq!(items, vec!["escalas", "acordes"]);
}

#[test]
fn a_tall_short_line_is_a_subheading() {
    let mut words = long_body(200.0);
    words.push(word("El modo lidio", 40.0, 160.0, 260.0, 274.0));
    words.extend(body(300.0));

    let blocks = build_blocks(words, (595.0, 842.0));
    let sub = blocks
        .iter()
        .find(|block| block.kind == BlockKind::Subheading)
        .expect("a subheading");
    assert_eq!(sub.text.trim(), "El modo lidio");
}

#[test]
fn a_short_body_line_is_not_a_subheading() {
    let mut words = long_body(200.0);
    words.push(word("nota corta", 40.0, 110.0, 250.0, 259.0));

    let blocks = build_blocks(words, (595.0, 842.0));
    assert!(blocks
        .iter()
        .all(|block| block.kind != BlockKind::Subheading));
}

#[test]
fn a_drop_cap_line_is_not_a_subheading() {
    let mut words = long_body(200.0);
    words.push(word("A", 40.0, 48.0, 250.0, 264.0));
    words.push(word("si", 50.0, 62.0, 255.0, 264.0));
    words.push(word("como", 64.0, 90.0, 255.0, 264.0));

    let blocks = build_blocks(words, (595.0, 842.0));
    assert!(blocks
        .iter()
        .all(|block| block.kind != BlockKind::Subheading));
}

#[test]
fn a_drop_cap_joins_the_word_it_belongs_to() {
    let words = vec![
        word("El", 40.0, 60.0, 72.0, 88.0),
        word("piano", 62.0, 96.0, 72.0, 88.0),
        word("A", 40.0, 95.0, 87.0, 197.0),
        word("unque", 90.0, 130.0, 120.0, 132.0),
        word("los", 135.0, 160.0, 120.0, 132.0),
        word("libros", 165.0, 200.0, 120.0, 132.0),
    ];
    let blocks = build_blocks(words, (595.0, 842.0));
    assert!(
        blocks
            .iter()
            .any(|block| block.text.contains("Aunque los libros")),
        "{blocks:?}"
    );
    assert!(blocks
        .iter()
        .all(|block| !block.text.starts_with("A unque")));
}

#[test]
fn a_single_letter_word_of_normal_size_is_not_a_drop_cap() {
    let words = vec![
        word("Nota", 40.0, 70.0, 100.0, 112.0),
        word("y", 75.0, 83.0, 100.0, 112.0),
        word("sobre", 86.0, 126.0, 100.0, 112.0),
    ];
    let blocks = build_blocks(words, (595.0, 842.0));
    assert!(
        blocks.iter().any(|block| block.text == "Nota y sobre"),
        "{blocks:?}"
    );
}

#[test]
fn a_line_of_punctuation_is_furniture() {
    let words = vec![
        word("========", 40.0, 200.0, 100.0, 101.0),
        word("&", 40.0, 48.0, 120.0, 129.0),
    ];
    let blocks = build_blocks(words, (595.0, 842.0));
    assert!(blocks.is_empty(), "{blocks:?}");
}

#[test]
fn a_title_letter_of_normal_size_is_not_a_drop_cap() {
    let mut words = long_body(200.0);
    for (text, x0, x1) in [
        ("Nota", 289.6, 338.1),
        ("sobre", 343.7, 396.8),
        ("la", 402.3, 422.6),
        ("terminología", 428.1, 558.3),
        ("y", 563.9, 576.1),
    ] {
        words.push(word(text, x0, x1, 65.8, 93.3));
    }
    for (text, x0, x1) in [
        ("las", 345.7, 374.0),
        ("cifras", 379.6, 433.6),
        ("de", 439.2, 462.9),
        ("los", 468.5, 495.0),
        ("acordes", 500.6, 576.0),
    ] {
        words.push(word(text, x0, x1, 95.8, 123.3));
    }

    let blocks = build_blocks(words, (595.0, 842.0));
    let title = blocks
        .iter()
        .find(|block| block.text.starts_with("Nota"))
        .expect("the title");
    assert_eq!(
        title.text, "Nota sobre la terminología y las cifras de los acordes",
        "{:?}",
        blocks
    );
    assert_eq!(title.kind, BlockKind::Subheading, "{:?}", blocks);
}

#[test]
fn a_word_gap_barely_wider_than_a_letter_gap_still_splits_words() {
    // Real page: letter gaps ~7.8 pt, word gaps ~15.5 pt, so the word gap is
    // just under twice the letter gap. The title must not lose its spaces.
    let mut words = Vec::new();
    let mut x = 40.0;
    for token in ["T", "E", "O", "R", "Í", "A"] {
        words.push(word(token, x, x + 10.0, 40.0, 62.0));
        x += 17.8;
    }
    x += 15.5 - 7.8;
    for token in ["D", "E", "L"] {
        words.push(word(token, x, x + 10.0, 40.0, 62.0));
        x += 17.8;
    }
    words.extend(body(100.0));
    words.extend(body(120.0));

    let blocks = build_blocks(words, (595.0, 842.0));
    let heading = blocks
        .iter()
        .find(|block| block.kind == BlockKind::Heading)
        .expect("the title is a heading");
    assert_eq!(heading.text, "TEORÍA DEL");
}

#[test]
fn build_blocks_assigns_unique_positive_ids() {
    let mut words = long_body(100.0);
    words.extend(long_body(120.0));
    words.extend(long_body(140.0));
    let blocks = build_blocks(words, (595.0, 842.0));
    assert!(blocks.len() > 1);
    let ids: Vec<u32> = blocks.iter().map(|block| block.id).collect();
    assert!(ids.iter().all(|id| *id > 0), "{ids:?}");
    let unique: std::collections::HashSet<_> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len(), "{ids:?}");
}

fn flow_block(id: u32, text: &str, y0: f32) -> TextBlock {
    TextBlock {
        id,
        rect: Rect::new(40.0, y0, 200.0, y0 + 10.0),
        text: text.to_owned(),
        kind: BlockKind::Prose,
        translation: None,
    }
}

#[test]
fn a_saved_flow_is_honored() {
    let blocks = vec![
        flow_block(1, "first", 100.0),
        flow_block(2, "second", 120.0),
    ];
    let saved = vec![FlowRef::Text { block: 2 }, FlowRef::Text { block: 1 }];
    let flow = resolve_flow(&blocks, &[], &[0, 1], Some(&saved));
    assert_eq!(
        flow,
        vec![FlowItem::Text { block: 1 }, FlowItem::Text { block: 0 }]
    );
}

#[test]
fn a_missing_block_is_merged_at_its_derived_position() {
    let blocks = vec![
        flow_block(1, "a", 100.0),
        flow_block(2, "b", 120.0),
        flow_block(3, "c", 140.0),
    ];
    let saved = vec![FlowRef::Text { block: 3 }, FlowRef::Text { block: 1 }];
    let flow = resolve_flow(&blocks, &[], &[0, 1, 2], Some(&saved));
    assert_eq!(
        flow,
        vec![
            FlowItem::Text { block: 2 },
            FlowItem::Text { block: 0 },
            FlowItem::Text { block: 1 },
        ]
    );
}

/// A figure, B text, C region, D text. The user moves D above C, so the saved
/// flow is [A, B, D, C]. A missed block E is recovered between B and C
/// geometrically: it must land between B and D, without moving D or C.
#[test]
fn a_recovered_block_enters_the_saved_flow_without_moving_anything() {
    let region = |id: u32, y0: f32, y1: f32| Region {
        id,
        kind: RegionKind::Score,
        rect: Rect::new(40.0, y0, 200.0, y1),
        system_ids: Vec::new(),
        caption: None,
        source: RegionSource::Auto,
        angle_deg: None,
        math: None,
    };
    let blocks = vec![
        flow_block(1, "B", 100.0),
        flow_block(2, "E", 200.0),
        flow_block(3, "D", 300.0),
    ];
    let regions = vec![region(1, 40.0, 80.0), region(2, 250.0, 290.0)];
    let saved = vec![
        FlowRef::Region { region: 1 },
        FlowRef::Text { block: 1 },
        FlowRef::Text { block: 3 },
        FlowRef::Region { region: 2 },
    ];

    let flow = resolve_flow(&blocks, &regions, &[0, 1, 2], Some(&saved));

    assert_eq!(
        flow,
        vec![
            FlowItem::Figure { region: 0 },
            FlowItem::Text { block: 0 },
            FlowItem::Text { block: 1 },
            FlowItem::Text { block: 2 },
            FlowItem::Figure { region: 1 },
        ]
    );
}

#[test]
fn a_ref_to_a_deleted_region_is_skipped() {
    let blocks = vec![flow_block(1, "a", 100.0)];
    let saved = vec![FlowRef::Region { region: 99 }, FlowRef::Text { block: 1 }];
    assert_eq!(
        resolve_flow(&blocks, &[], &[0], Some(&saved)),
        vec![FlowItem::Text { block: 0 }]
    );
}

#[test]
fn running_headers_are_not_content_flow() {
    let mut header = flow_block(1, "T E O R I A", 20.0);
    header.kind = BlockKind::RunningHeader;
    let blocks = vec![header, flow_block(2, "body", 100.0)];
    let flow = resolve_flow(&blocks, &[], &[0, 1], None);
    assert_eq!(flow, vec![FlowItem::Text { block: 1 }]);
}
