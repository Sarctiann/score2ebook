use score2ebook_core::model::{BlockKind, Document, Page};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{build_epub, detect_pages, Options};
use score2ebook_core::project::DetectionMode;
use score2ebook_testkit::{build_fixture, build_styled_fixture, FixtureKind, StyledRun};

const BODY: [&str; 3] = [
    "Pages hold text blocks arranged in reading order",
    "Headings and listings are classified from geometry",
    "and exported as semantic elements for translation",
];

fn body_runs(y_first: f32) -> Vec<StyledRun> {
    BODY.iter()
        .enumerate()
        .map(|(index, line)| {
            StyledRun::new(line, 40.0, y_first + index as f32 * 18.0, 11.0, "helv")
        })
        .collect()
}

fn detect_book(pdf_path: &std::path::Path) -> Document {
    let pdf = PdfDoc::open(pdf_path).unwrap();
    let options = Options {
        detection_mode: DetectionMode::Book,
        ..Options::default()
    };
    detect_pages(&pdf, &options, None).unwrap()
}

fn detect_styled(runs: &[StyledRun]) -> Document {
    let fixture = build_styled_fixture(runs);
    detect_book(fixture.path())
}

fn page_text(page: &Page) -> Vec<(&str, BlockKind)> {
    page.text
        .iter()
        .map(|block| (block.text.as_str(), block.kind))
        .collect()
}

fn block<'a>(doc: &'a Document, needle: &str) -> &'a score2ebook_core::model::TextBlock {
    doc.pages[0]
        .text
        .iter()
        .find(|block| block.text.contains(needle))
        .unwrap_or_else(|| {
            panic!(
                "missing block containing {needle:?}: {:?}",
                page_text(&doc.pages[0])
            )
        })
}

#[test]
fn numbered_section_title_becomes_heading() {
    let mut runs = body_runs(400.0);
    runs.push(StyledRun::new("1.7.4 Files", 40.0, 80.0, 16.0, "hebo"));
    let doc = detect_styled(&runs);
    let heading = block(&doc, "1.7.4 Files");
    assert_eq!(
        heading.kind,
        BlockKind::Heading,
        "{:?}",
        page_text(&doc.pages[0])
    );
    assert_eq!(heading.text, "1.7.4 Files");
}

#[test]
fn chapter_label_becomes_heading() {
    let mut runs = body_runs(400.0);
    runs.push(StyledRun::new("Chapter 3", 40.0, 80.0, 11.0, "helv"));
    runs.push(StyledRun::new(
        "Chapter 3 Overview",
        40.0,
        120.0,
        11.0,
        "helv",
    ));
    runs.push(StyledRun::new(
        "Chapter 3 describes a long sentence ending in a period.",
        40.0,
        160.0,
        11.0,
        "helv",
    ));
    let doc = detect_styled(&runs);
    assert_eq!(
        block(&doc, "Chapter 3").kind,
        BlockKind::Heading,
        "{:?}",
        page_text(&doc.pages[0])
    );
    assert_eq!(block(&doc, "Chapter 3 Overview").kind, BlockKind::Heading);
    assert_eq!(
        block(&doc, "describes a long sentence").kind,
        BlockKind::Prose
    );
}

#[test]
fn numbered_list_stays_list_item() {
    let mut runs = body_runs(400.0);
    runs.push(StyledRun::new("1. First item", 40.0, 80.0, 11.0, "helv"));
    runs.push(StyledRun::new("1. Introduction", 40.0, 140.0, 11.0, "hebo"));
    let doc = detect_styled(&runs);
    let item = block(&doc, "First item");
    assert_eq!(
        item.kind,
        BlockKind::ListItem,
        "{:?}",
        page_text(&doc.pages[0])
    );
    assert_eq!(item.text, "First item");
    let heading = block(&doc, "Introduction");
    assert_eq!(heading.kind, BlockKind::Heading);
    assert_eq!(heading.text, "1. Introduction");
}

#[test]
fn mixed_case_bold_short_line_becomes_heading() {
    let mut runs = body_runs(400.0);
    runs.push(StyledRun::new("Systems Overview", 40.0, 80.0, 11.0, "hebo"));
    // A bold phrase inside a regular paragraph stays prose: the line keeps its
    // sentence and most of its words are not bold.
    runs.push(StyledRun::new("The system ", 40.0, 140.0, 11.0, "cour"));
    runs.push(StyledRun::new(
        "overview",
        40.0 + 11.0 * 6.6,
        140.0,
        11.0,
        "cobo",
    ));
    runs.push(StyledRun::new(
        " describes each device.",
        40.0 + 11.0 * 6.6 + 8.0 * 6.6,
        140.0,
        11.0,
        "cour",
    ));
    let doc = detect_styled(&runs);
    assert_eq!(
        block(&doc, "Systems Overview").kind,
        BlockKind::Heading,
        "{:?}",
        page_text(&doc.pages[0])
    );
    let sentence = block(&doc, "describes each device");
    assert_eq!(sentence.kind, BlockKind::Prose);
    assert!(sentence.text.contains("The system overview"));
}

#[test]
fn code_listing_is_code_with_newlines_and_indentation() {
    let mut runs = body_runs(400.0);
    runs.push(StyledRun::new("if (a < b) {", 40.0, 160.0, 10.0, "cour"));
    runs.push(StyledRun::new("    run(task);", 40.0, 174.0, 10.0, "cour"));
    runs.push(StyledRun::new("}", 40.0, 188.0, 10.0, "cour"));
    runs.push(StyledRun::new("Call", 40.0, 230.0, 11.0, "helv"));
    runs.push(StyledRun::new("run", 66.0, 230.0, 10.0, "cour"));
    runs.push(StyledRun::new("now", 86.0, 230.0, 11.0, "helv"));
    let doc = detect_styled(&runs);
    let code = doc.pages[0]
        .text
        .iter()
        .find(|block| block.kind == BlockKind::Code)
        .unwrap_or_else(|| panic!("no code block: {:?}", page_text(&doc.pages[0])));
    assert_eq!(code.text, "if (a < b) {\n    run(task);\n}");
    assert!(doc.pages[0]
        .text
        .iter()
        .filter(|block| block.text.contains("run(task)"))
        .all(|block| block.kind == BlockKind::Code));
    let inline = block(&doc, "Call run now");
    assert_eq!(inline.kind, BlockKind::Prose);
}

#[test]
fn code_and_headings_render_semantically() {
    let mut runs = body_runs(400.0);
    runs.push(StyledRun::new("1.7.4 Files", 40.0, 80.0, 16.0, "hebo"));
    runs.push(StyledRun::new("if (a < b) {", 40.0, 160.0, 10.0, "cour"));
    runs.push(StyledRun::new("    run(task);", 40.0, 174.0, 10.0, "cour"));
    runs.push(StyledRun::new("}", 40.0, 188.0, 10.0, "cour"));
    let doc = detect_styled(&runs);
    let book = build_epub(&doc, &[], "en").unwrap();
    let html = score2ebook_core::epub::chapter_xhtml(&book.chapters[0], "en");
    assert!(html.contains("<h2>1.7.4 Files</h2>"), "{html}");
    assert!(
        html.contains("<pre><code>if (a &lt; b) {\n    run(task);\n}</code></pre>"),
        "{html}"
    );
}

#[test]
fn music_block_classification_is_unchanged() {
    let music = build_fixture(FixtureKind::MusicStaves);
    let pdf = PdfDoc::open(music.path()).unwrap();
    let options = Options {
        detection_mode: DetectionMode::Music,
        ..Options::default()
    };
    let doc = detect_pages(&pdf, &options, None).unwrap();
    assert!(doc.pages[0]
        .text
        .iter()
        .all(|block| block.kind != BlockKind::Code));

    let chapter = build_fixture(FixtureKind::ChapterPage);
    let pdf = PdfDoc::open(chapter.path()).unwrap();
    let doc = detect_pages(&pdf, &options, None).unwrap();
    assert!(doc.pages[0]
        .text
        .iter()
        .any(|block| block.kind == BlockKind::Heading && block.text == "CAPÍTULO UNO"));
    assert!(doc.pages[0]
        .text
        .iter()
        .all(|block| block.kind != BlockKind::Code));
}
