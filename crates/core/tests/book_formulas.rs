use score2ebook_core::book::build_book_blocks;
use score2ebook_core::epub::ChapterItem;
use score2ebook_core::formulas::{detect_formulas, formula_regions};
use score2ebook_core::model::{FlowRef, MathInfo, PageKind, Rect, RegionKind};
use score2ebook_core::pdf::{PdfDoc, Word, WordStyle};
use score2ebook_core::pipeline::{
    build_epub, detect_pages, figure_alt, render_page_crops, Options,
};
use score2ebook_core::project::DetectionMode;
use score2ebook_core::textflow::{book_flow, FlowItem};
use score2ebook_testkit::{
    build_scanned_fixture, build_styled_fixture, tesseract_has_spanish, StyledRun,
};

const PAGE: (f32, f32) = (500.0, 700.0);
const BODY: f32 = 10.0;

fn styled(text: &str, x: f32, y: f32, style: WordStyle) -> Word {
    let width = text.chars().count().max(1) as f32 * 5.0;
    Word {
        text: text.to_owned(),
        rect: Rect::new(x, y, x + width, y + 10.0),
        style: WordStyle {
            font_size: 10.0,
            ..style
        },
    }
}

fn layout_line(
    text: &str,
    x: f32,
    y: f32,
    token_style: impl Fn(&str, usize) -> WordStyle,
) -> Vec<Word> {
    let mut words = Vec::new();
    let mut cursor = x;
    for (index, token) in text.split_whitespace().enumerate() {
        let word = styled(token, cursor, y, token_style(token, index));
        cursor = word.rect.x1 + 2.5;
        words.push(word);
    }
    words
}

fn equation_fixture() -> tempfile::NamedTempFile {
    build_styled_fixture(&[
        StyledRun::new(
            "Prose paragraph explains how the system stores values",
            40.0,
            100.0,
            11.0,
            "helv",
        ),
        StyledRun::new(
            "and how each page is classified by layout geometry",
            40.0,
            118.0,
            11.0,
            "helv",
        ),
        StyledRun::new("a + b = c", 200.0, 200.0, 11.0, "helv"),
        StyledRun::new(
            "Closing prose after the equation continues the text",
            40.0,
            260.0,
            11.0,
            "helv",
        ),
        StyledRun::new(
            "and keeps the reading flow around the formula image",
            40.0,
            278.0,
            11.0,
            "helv",
        ),
    ])
}

#[test]
fn display_equation_becomes_formula_region() {
    let above = layout_line(
        "Introductory prose line about systems here",
        40.0,
        100.0,
        |_, _| WordStyle::default(),
    );
    let equation = layout_line("a² + b² = c²", 200.0, 180.0, |_, _| WordStyle::default());
    let below = layout_line(
        "Closing prose line after the equation",
        40.0,
        250.0,
        |_, _| WordStyle::default(),
    );
    let words: Vec<Word> = above
        .iter()
        .chain(&equation)
        .chain(&below)
        .cloned()
        .collect();

    let detection = detect_formulas(&words, PAGE, BODY, &[]);
    assert_eq!(detection.formulas.len(), 1, "{:?}", detection.formulas);
    let formula = &detection.formulas[0];
    assert!(formula.display);
    let absorbed: String = formula
        .absorbed
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        absorbed.contains("a²") && absorbed.contains('='),
        "{absorbed}"
    );
    assert!(detection
        .remaining_words
        .iter()
        .all(|word| !word.text.contains('²') && word.text != "="));
    assert_eq!(detection.remaining_words.len(), above.len() + below.len());

    let blocks = build_book_blocks(detection.remaining_words.clone(), PAGE, BODY);
    assert_eq!(blocks.blocks.len(), 2, "{:?}", blocks.blocks);
    assert!(blocks.blocks[0].rect.y1 < formula.rect.y0);
    assert!(blocks.blocks[1].rect.y0 > formula.rect.y1);

    let regions = formula_regions(&detection.formulas, 3);
    assert_eq!(regions.len(), 1);
    assert_eq!(regions[0].id, 3);
    assert_eq!(regions[0].kind, RegionKind::Formula);
    assert_eq!(
        regions[0].math,
        Some(MathInfo {
            display: true,
            latex: None,
        })
    );
}

#[test]
fn synthetic_pdf_display_equation_becomes_formula_region() {
    let fixture = equation_fixture();
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    let options = Options {
        detection_mode: DetectionMode::Book,
        ..Options::default()
    };
    let doc = detect_pages(&pdf, &options, None).unwrap();
    let page = &doc.pages[0];
    let formulas: Vec<_> = page
        .regions
        .iter()
        .filter(|region| region.kind == RegionKind::Formula)
        .collect();
    assert_eq!(formulas.len(), 1, "{:?}", page.regions);
    let formula = formulas[0];
    assert_eq!(formula.math.as_ref().map(|math| math.display), Some(true));
    assert_eq!(
        formula.math.as_ref().and_then(|math| math.latex.clone()),
        None
    );
    assert!(
        page.text.iter().all(|block| !block.text.contains('=')),
        "{:?}",
        page.text
    );
    assert!(
        page.absorbed.iter().any(|block| block.text.contains('=')),
        "{:?}",
        page.absorbed
    );
    assert!(page
        .text
        .iter()
        .any(|block| block.text.starts_with("Prose paragraph")));
    assert!(page
        .text
        .iter()
        .any(|block| block.text.starts_with("Closing prose")));

    let flow = page.flow.as_ref().expect("book flow stored");
    let above = page
        .text
        .iter()
        .find(|block| block.text.starts_with("Prose paragraph"))
        .unwrap();
    let below = page
        .text
        .iter()
        .find(|block| block.text.starts_with("Closing prose"))
        .unwrap();
    let position = |reference: FlowRef| {
        flow.iter()
            .position(|item| *item == reference)
            .unwrap_or_else(|| panic!("missing flow item {reference:?}: {flow:?}"))
    };
    assert!(
        position(FlowRef::Text { block: above.id })
            < position(FlowRef::Region { region: formula.id })
    );
    assert!(
        position(FlowRef::Region { region: formula.id })
            < position(FlowRef::Text { block: below.id })
    );
}

#[test]
fn inline_math_with_strong_signal_is_formula() {
    let shifted = |token: &str, _: usize| WordStyle {
        baseline_y: if token.contains('²') { 106.5 } else { 110.0 },
        ..WordStyle::default()
    };
    let words = layout_line("The value x² + y² grows fast.", 40.0, 100.0, shifted);
    let detection = detect_formulas(&words, PAGE, BODY, &[]);
    assert_eq!(detection.formulas.len(), 1, "{:?}", detection.formulas);
    let formula = &detection.formulas[0];
    assert!(!formula.display);
    assert!(
        (formula.rect.width() - 32.0).abs() < 8.0,
        "{:?}",
        formula.rect
    );
    assert!(formula
        .absorbed
        .iter()
        .any(|block| block.text.contains("x²")));
    let remaining: Vec<&str> = detection
        .remaining_words
        .iter()
        .map(|word| word.text.as_str())
        .collect();
    assert_eq!(remaining, vec!["The", "value", "grows", "fast."]);

    let blocks = build_book_blocks(detection.remaining_words.clone(), PAGE, BODY);
    assert_eq!(blocks.blocks.len(), 2, "{:?}", blocks.blocks);
    let left = blocks
        .blocks
        .iter()
        .position(|block| block.text.starts_with("The value"))
        .unwrap();
    let right = blocks
        .blocks
        .iter()
        .position(|block| block.text.starts_with("grows fast"))
        .unwrap();
    let regions = formula_regions(&detection.formulas, 1);
    assert_eq!(
        regions[0].math,
        Some(MathInfo {
            display: false,
            latex: None,
        })
    );
    let order: Vec<usize> = (0..blocks.blocks.len()).collect();
    let flow = book_flow(&blocks.blocks, &order, &regions);
    assert_eq!(
        flow,
        vec![
            FlowItem::Text { block: left },
            FlowItem::Figure { region: 0 },
            FlowItem::Text { block: right },
        ]
    );
}

#[test]
fn single_operator_expression_in_sentence_stays_prose() {
    let words = layout_line("The area is a×b square units.", 40.0, 100.0, |_, _| {
        WordStyle::default()
    });
    let detection = detect_formulas(&words, PAGE, BODY, &[]);
    assert!(detection.formulas.is_empty(), "{:?}", detection.formulas);
    assert_eq!(detection.remaining_words, words);
}

#[test]
fn code_and_scanned_pages_never_produce_formulas() {
    let code = layout_line("x² + y² = z²", 60.0, 100.0, |_, _| WordStyle::default());
    let code_rect = Rect::new(50.0, 90.0, 200.0, 120.0);
    let detection = detect_formulas(&code, PAGE, BODY, &[code_rect]);
    assert!(detection.formulas.is_empty(), "{:?}", detection.formulas);
    assert_eq!(detection.remaining_words, code);

    if !tesseract_has_spanish() {
        return;
    }
    let fixture = build_scanned_fixture();
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    let options = Options {
        detection_mode: DetectionMode::Book,
        ..Options::default()
    };
    let doc = detect_pages(&pdf, &options, None).unwrap();
    let page = &doc.pages[0];
    assert_eq!(page.kind, PageKind::Scanned);
    assert!(
        page.regions
            .iter()
            .all(|region| region.kind != RegionKind::Formula),
        "{:?}",
        page.regions
    );
}

#[test]
fn formula_render_and_alt_are_images() {
    let fixture = equation_fixture();
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    let options = Options {
        detection_mode: DetectionMode::Book,
        ..Options::default()
    };
    let doc = detect_pages(&pdf, &options, None).unwrap();
    let page = &doc.pages[0];
    let region = page
        .regions
        .iter()
        .find(|region| region.kind == RegionKind::Formula)
        .expect("formula region");
    assert_eq!(figure_alt(region, "en"), "Formula");
    assert_eq!(figure_alt(region, "es"), "Fórmula");

    let crops = render_page_crops(&pdf, page, &options).unwrap();
    assert_eq!(crops.len(), page.regions.len());
    let indexed: Vec<(u32, _)> = crops
        .into_iter()
        .enumerate()
        .map(|(index, image)| (index as u32, image))
        .collect();
    let book = build_epub(&doc, &indexed, "en").unwrap();
    let items: Vec<&ChapterItem> = book
        .chapters
        .iter()
        .flat_map(|chapter| &chapter.items)
        .collect();
    assert!(items
        .iter()
        .any(|item| matches!(item, ChapterItem::Image { alt, .. } if alt == "Formula")));
    assert!(items.iter().all(|item| match item {
        ChapterItem::Paragraph { text, .. } | ChapterItem::ListItem { text, .. } => {
            !text.contains('=') && !text.contains("a + b")
        }
        _ => true,
    }));
    assert!(page.absorbed.iter().any(|block| block.text.contains('=')));
}
