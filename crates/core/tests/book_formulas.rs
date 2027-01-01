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

fn sized(text: &str, x: f32, y: f32, width: f32, size: f32, style: WordStyle) -> Word {
    Word {
        text: text.to_owned(),
        rect: Rect::new(x, y, x + width, y + size),
        style: WordStyle {
            font_size: size,
            ..style
        },
    }
}

#[test]
fn single_operator_heading_line_is_not_a_display_formula() {
    let mut words: Vec<Word> = Vec::new();
    // A running header at the far left and long body lines: the column edge
    // must come from the body lines, not from the header.
    words.push(sized(
        "38 Chapter 1 A Tour of Computer Systems",
        40.0,
        30.0,
        220.0,
        9.0,
        WordStyle::default(),
    ));
    for row in 0..12 {
        let y = 100.0 + row as f32 * 12.0;
        let text = if row == 2 {
            "1.1 Information Is Bits + Context 39"
        } else {
            "Body prose line with enough characters for a column sample"
        };
        words.extend(layout_line(text, 100.0, y, |_, _| WordStyle::default()));
    }
    let detection = detect_formulas(&words, PAGE, BODY, &[]);
    assert!(
        detection.formulas.is_empty(),
        "heading-like TOC line became a formula: {:?}",
        detection.formulas
    );
    assert_eq!(detection.remaining_words.len(), words.len());
}

#[test]
fn drop_cap_paragraph_stays_prose() {
    // Drop cap A spanning two lines, followed by italic words on the first line.
    let mut cap_and_line = Vec::new();
    cap_and_line.push(sized(
        "A",
        40.0,
        100.0,
        15.0,
        26.0,
        WordStyle {
            baseline_y: 132.0,
            ..WordStyle::default()
        },
    ));
    let italic = WordStyle {
        italic: true,
        baseline_y: 108.0,
        ..WordStyle::default()
    };
    let regular = WordStyle {
        baseline_y: 108.0,
        ..WordStyle::default()
    };
    let mut cursor = 55.0;
    for (token, style) in [
        ("computer", italic),
        ("system", italic),
        ("consists", regular),
        ("of", regular),
        ("hardware", regular),
        ("and", regular),
        ("software", regular),
    ] {
        let word = sized(token, cursor, 100.0, 30.0, 10.0, style);
        cursor = word.rect.x1 + 2.5;
        cap_and_line.push(word);
    }
    let line_style = WordStyle {
        baseline_y: 120.0,
        ..WordStyle::default()
    };
    let mut words = cap_and_line;
    words.extend(layout_line(
        "gether to run application programs.",
        55.0,
        112.0,
        |_, _| line_style,
    ));
    for (row, text) in [
        "Closing prose line shows that the rest of the paragraph",
        "continues on normal body lines below the opening line",
    ]
    .iter()
    .enumerate()
    {
        words.extend(layout_line(text, 40.0, 160.0 + row as f32 * 12.0, |_, _| {
            WordStyle {
                baseline_y: 166.0 + row as f32 * 12.0,
                ..WordStyle::default()
            }
        }));
    }

    let detection = detect_formulas(&words, PAGE, BODY, &[]);
    assert!(
        detection.formulas.is_empty(),
        "drop-cap paragraph produced formulas: {:?}",
        detection.formulas
    );
    assert_eq!(detection.remaining_words.len(), words.len());

    let blocks = build_book_blocks(words, PAGE, BODY);
    let opening = blocks
        .blocks
        .iter()
        .find(|block| block.text.contains("computer"))
        .expect("opening paragraph");
    assert!(
        opening.text.starts_with("A computer system consists"),
        "drop cap broke the opening words: {:?}",
        opening.text
    );
    assert!(
        !opening.text.contains("Agether"),
        "drop cap joined the second line: {:?}",
        opening.text
    );
}

#[test]
fn adjacent_prose_and_figure_labels_do_not_become_an_inline_formula() {
    let mut words = layout_line("the complexity of the", 40.0, 219.0, |_, _| WordStyle {
        baseline_y: 226.0,
        ..WordStyle::default()
    });
    words.extend(layout_line(
        "Operating system Processor Main memory I/O devices",
        180.0,
        217.0,
        |_, _| WordStyle {
            font_size: 7.0,
            baseline_y: 223.0,
            ..WordStyle::default()
        },
    ));
    let detection = detect_formulas(&words, PAGE, BODY, &[]);
    assert!(
        detection.formulas.is_empty(),
        "prose line merged with figure labels: {:?}",
        detection.formulas
    );
    assert_eq!(detection.remaining_words.len(), words.len());
}

#[test]
fn numbered_code_listing_becomes_code_block_and_never_a_formula() {
    let mono = WordStyle {
        monospace: true,
        baseline_y: 108.0,
        ..WordStyle::default()
    };
    let number = WordStyle {
        baseline_y: 108.0,
        ..WordStyle::default()
    };
    let mut words = Vec::new();
    for (row, number_text, code) in [
        (100.0_f32, "1", vec!["#include", "<stdio.h>"]),
        (112.0, "2", vec![]),
        (124.0, "3", vec!["int", "main()"]),
    ] {
        words.push(sized(number_text, 30.0, row, 4.0, 7.0, number));
        let mut cursor = 50.0;
        for token in code {
            let word = sized(token, cursor, row, token.len() as f32 * 5.0, 10.0, mono);
            cursor = word.rect.x1 + 5.0;
            words.push(word);
        }
    }
    let blocks = build_book_blocks(words.clone(), PAGE, BODY);
    let code = blocks
        .blocks
        .iter()
        .find(|block| block.kind == score2ebook_core::model::BlockKind::Code)
        .unwrap_or_else(|| panic!("no code block: {:?}", blocks.blocks));
    assert!(code.text.contains("#include <stdio.h>"), "{}", code.text);
    assert!(code.text.contains("int main()"), "{}", code.text);

    let detection = detect_formulas(&words, PAGE, BODY, &[code.rect]);
    assert!(
        detection.formulas.is_empty(),
        "code listing became a formula: {:?}",
        detection.formulas
    );
}

#[test]
fn stacked_fraction_absorbs_multi_digit_numerators() {
    let mut words = layout_line(
        "Opening prose line sets the column edges for the page layout here",
        40.0,
        50.0,
        |_, _| WordStyle::default(),
    );
    for (text, x, y, width) in [
        ("1,000", 205.0_f32, 88.0_f32, 27.0_f32),
        ("1,000k", 250.0, 88.0, 32.0),
        ("300", 195.0, 100.0, 15.0),
        ("+", 212.0, 100.0, 6.0),
        ("20", 220.0, 100.0, 10.0),
        ("=", 238.0, 100.0, 6.0),
        ("300", 250.0, 100.0, 15.0),
        ("+", 267.0, 100.0, 6.0),
        ("20k", 275.0, 100.0, 15.0),
    ] {
        words.push(sized(text, x, y, width, 10.0, WordStyle::default()));
    }
    words.extend(layout_line(
        "Closing prose line sets the column edges for the page layout here",
        40.0,
        150.0,
        |_, _| WordStyle::default(),
    ));
    let detection = detect_formulas(&words, PAGE, BODY, &[]);
    let display: Vec<&score2ebook_core::formulas::FormulaSegment> =
        detection.formulas.iter().filter(|f| f.display).collect();
    assert_eq!(display.len(), 1, "{:?}", detection.formulas);
    let absorbed: String = display[0]
        .absorbed
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(absorbed.contains("1,000"), "{absorbed}");
    assert!(absorbed.contains("1,000k"), "{absorbed}");
    assert!(
        detection
            .remaining_words
            .iter()
            .all(|word| word.text != "1,000" && word.text != "1,000k"),
        "numerator leaked into prose"
    );
    assert!(display[0].rect.y0 <= 88.0, "{:?}", display[0].rect);
}

#[test]
fn table_label_row_does_not_ride_along_with_a_formula_line() {
    let mut words = layout_line(
        "Opening prose line sets the column edges for the page layout here",
        40.0,
        50.0,
        |_, _| WordStyle::default(),
    );
    for (text, x, y, width) in [
        ("Stage", 150.0_f32, 100.0_f32, 25.0_f32),
        ("cmovXX", 180.0, 100.0, 30.0),
        ("rA,", 215.0, 100.0, 15.0),
        ("rB", 233.0, 100.0, 10.0),
        ("valE", 180.0, 112.0, 20.0),
        ("←0", 205.0, 112.0, 10.0),
        ("+", 220.0, 112.0, 6.0),
        ("valA", 230.0, 112.0, 20.0),
    ] {
        words.push(sized(text, x, y, width, 10.0, WordStyle::default()));
    }
    words.extend(layout_line(
        "Closing prose line sets the column edges for the page layout here",
        40.0,
        160.0,
        |_, _| WordStyle::default(),
    ));
    let detection = detect_formulas(&words, PAGE, BODY, &[]);
    let absorbed: String = detection
        .formulas
        .iter()
        .flat_map(|formula| formula.absorbed.iter())
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        !absorbed.contains("Stage") && !absorbed.contains("cmovXX"),
        "{absorbed}"
    );
    assert!(
        detection
            .remaining_words
            .iter()
            .any(|word| word.text == "Stage"),
        "table label was absorbed"
    );
}

#[test]
fn stacked_fraction_keeps_its_numerator_in_one_display_formula() {
    let mut words = layout_line(
        "Opening prose line sets the column edges for the page layout here",
        40.0,
        50.0,
        |_, _| WordStyle::default(),
    );
    for (text, x, y) in [
        ("S", 200.0_f32, 100.0_f32),
        ("=", 212.0, 100.0),
        ("1", 220.0, 88.0),
        ("(1", 214.0, 112.0),
        ("−α)", 230.0, 112.0),
        ("+", 252.0, 112.0),
        ("α/k", 262.0, 112.0),
    ] {
        words.push(sized(text, x, y, 12.0, 10.0, WordStyle::default()));
    }
    words.extend(layout_line(
        "Closing prose line sets the column edges for the page layout here",
        40.0,
        150.0,
        |_, _| WordStyle::default(),
    ));
    let detection = detect_formulas(&words, PAGE, BODY, &[]);
    let display: Vec<&score2ebook_core::formulas::FormulaSegment> =
        detection.formulas.iter().filter(|f| f.display).collect();
    assert_eq!(display.len(), 1, "{:?}", detection.formulas);
    let absorbed: String = display[0]
        .absorbed
        .iter()
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    assert!(absorbed.contains("S ="), "{absorbed}");
    assert!(absorbed.contains("1"), "{absorbed}");
    assert!(absorbed.contains("α/k"), "{absorbed}");
    assert!(
        detection
            .remaining_words
            .iter()
            .all(|word| word.text != "1"),
        "numerator leaked into prose"
    );
}
