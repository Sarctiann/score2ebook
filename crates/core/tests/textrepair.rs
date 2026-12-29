use score2ebook_core::bundle::{read_bundle_bytes, write_bundle_bytes};
use score2ebook_core::model::{
    BlockKind, Document, Meta, Page, PageKind, PageTextRepair, Rect, RepairedText, ReviewStatus,
    TextBlock, TextRepairRule,
};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_core::project::{DetectionMode, Project, Settings, PROJECT_VERSION};
use score2ebook_core::textrepair::{repair_page, restore_original};
use score2ebook_testkit::{build_styled_fixture, StyledRun};

fn block(id: u32, text: &str, kind: BlockKind) -> TextBlock {
    TextBlock {
        id,
        rect: Rect::new(
            40.0,
            60.0 + id as f32 * 20.0,
            400.0,
            72.0 + id as f32 * 20.0,
        ),
        text: text.to_owned(),
        kind,
        translation: None,
    }
}

fn page_with(text: Vec<TextBlock>, absorbed: Vec<TextBlock>) -> Page {
    Page {
        index: 0,
        size: (595.0, 842.0),
        kind: PageKind::Vector,
        columns: Vec::new(),
        text,
        systems: Vec::new(),
        regions: Vec::new(),
        absorbed_blocks: absorbed.len() as u32,
        absorbed,
        skew_deg: 0.0,
        findings: Vec::new(),
        review: ReviewStatus::Pending,
        flow: None,
        translation: None,
        text_repair: None,
    }
}

fn document(page: Page) -> Document {
    Document {
        source: "synthetic.pdf".to_owned(),
        meta: Meta {
            title: "Synthetic".to_owned(),
            author: None,
        },
        pages: vec![page],
        chapters: Vec::new(),
    }
}

#[test]
fn missing_space_after_sentence_punctuation_is_repaired() {
    let mut page = page_with(
        vec![block(
            7,
            "Shared libraries.Near the middle",
            BlockKind::Prose,
        )],
        Vec::new(),
    );
    repair_page(&mut page);
    assert_eq!(page.text[0].text, "Shared libraries. Near the middle");
    assert_eq!(
        page.text_repair,
        Some(PageTextRepair {
            version: 1,
            blocks: vec![RepairedText {
                block: 7,
                original: "Shared libraries.Near the middle".to_owned(),
                repaired: "Shared libraries. Near the middle".to_owned(),
                rules: vec![TextRepairRule::MissingSpace],
            }],
        })
    );
}

#[test]
fn direct_dotted_number_repairs() {
    let mut page = page_with(vec![block(1, "1.7.4Files", BlockKind::Prose)], Vec::new());
    repair_page(&mut page);
    assert_eq!(page.text[0].text, "1.7.4 Files", "{:?}", page.text_repair);
}

#[test]
fn ligature_mojibake_is_repaired() {
    let mut page = page_with(
        vec![
            block(1, "The ﬁle and ﬂow rules stay stable.", BlockKind::Prose),
            block(
                2,
                "Mojibake ï¬\u{81}le and ï¬‚ow decoded.",
                BlockKind::Prose,
            ),
            block(
                3,
                "Accents canción and naïve stay intact.",
                BlockKind::Prose,
            ),
            block(4, "CafÃ© unrelated mojibake stays.", BlockKind::Prose),
        ],
        Vec::new(),
    );
    repair_page(&mut page);
    assert_eq!(page.text[0].text, "The file and flow rules stay stable.");
    assert_eq!(page.text[1].text, "Mojibake file and flow decoded.");
    assert_eq!(page.text[2].text, "Accents canción and naïve stay intact.");
    assert_eq!(page.text[3].text, "CafÃ© unrelated mojibake stays.");

    let record = page.text_repair.expect("repair record");
    assert_eq!(record.version, 1);
    assert_eq!(record.blocks.len(), 2);
    assert!(record
        .blocks
        .iter()
        .all(|entry| entry.rules == vec![TextRepairRule::Ligature]));
}

#[test]
fn clean_music_text_is_unchanged() {
    let texts = [
        "The chord C7 leads to 2/4 in the next section.",
        "Visit https://example.com/docs/v1.2 for details.",
        "See e.g. Fig.1 and main.rs for the definition.",
        "Spanish text with canción, niño and över.",
        "Version 1.7.4 and report.tar.gz stay untouched.",
        "Shared libraries. Near the middle stays clean.",
        "A ratio 3:4 and time 12:30 remain untouched.",
        "Compact C7 2/4 e.g. i.e. https://example.org/a.b",
    ];
    let blocks: Vec<TextBlock> = texts
        .iter()
        .enumerate()
        .map(|(index, text)| block(index as u32 + 1, text, BlockKind::Prose))
        .collect();
    let original = blocks.clone();
    let mut page = page_with(blocks, Vec::new());
    repair_page(&mut page);
    assert_eq!(page.text, original);
    assert_eq!(page.text_repair, None);
}

#[test]
fn compound_colons_are_not_split_but_prose_colons_are() {
    let mut page = page_with(
        vec![
            block(
                1,
                "This book (known as CS:APP) explains the chap:top notation.",
                BlockKind::Prose,
            ),
            block(2, "Note:this colon ends a label.", BlockKind::Prose),
        ],
        Vec::new(),
    );
    repair_page(&mut page);
    assert_eq!(
        page.text[0].text,
        "This book (known as CS:APP) explains the chap:top notation."
    );
    assert_eq!(page.text[1].text, "Note: this colon ends a label.");
    let record = page.text_repair.expect("repair record");
    assert_eq!(record.blocks.len(), 1);
    assert_eq!(record.blocks[0].block, 2);
}

#[test]
fn code_and_absorbed_blocks_are_never_repaired() {
    let mut page = page_with(
        vec![
            block(
                1,
                "if (a < b) { open(\"libraries.Near\"); }",
                BlockKind::Code,
            ),
            block(2, "Running.Header stays", BlockKind::RunningHeader),
            block(3, "Shared libraries.Near the middle", BlockKind::Prose),
        ],
        vec![block(9, "Absorbed libraries.Near text", BlockKind::Prose)],
    );
    repair_page(&mut page);
    assert_eq!(
        page.text[0].text,
        "if (a < b) { open(\"libraries.Near\"); }"
    );
    assert_eq!(page.text[1].text, "Running.Header stays");
    assert_eq!(page.text[2].text, "Shared libraries. Near the middle");
    assert_eq!(page.absorbed[0].text, "Absorbed libraries.Near text");

    let record = page.text_repair.expect("repair record");
    assert_eq!(record.blocks.len(), 1);
    assert_eq!(record.blocks[0].block, 3);
}

#[test]
fn repair_is_idempotent_and_preserves_original() {
    let mut page = page_with(
        vec![block(
            7,
            "Shared libraries.Near the middle",
            BlockKind::Prose,
        )],
        Vec::new(),
    );
    repair_page(&mut page);
    let first = page.clone();
    repair_page(&mut page);
    assert_eq!(page, first);

    restore_original(&mut page, 7).unwrap();
    assert_eq!(page.text[0].text, "Shared libraries.Near the middle");
    assert_eq!(page.text_repair, first.text_repair);

    let before = page.clone();
    assert!(restore_original(&mut page, 99).is_err());
    assert_eq!(page, before);
}

#[test]
fn repair_runs_before_heading_classification() {
    let fixture = build_styled_fixture(&[
        StyledRun::new("1.7.4Files", 40.0, 80.0, 16.0, "hebo"),
        StyledRun::new(
            "Pages hold text blocks arranged in reading order",
            40.0,
            400.0,
            11.0,
            "helv",
        ),
        StyledRun::new(
            "Headings and listings are classified from geometry",
            40.0,
            418.0,
            11.0,
            "helv",
        ),
    ]);
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    let options = Options {
        detection_mode: DetectionMode::Book,
        ..Options::default()
    };
    let doc = detect_pages(&pdf, &options, None).unwrap();
    let page = &doc.pages[0];
    let heading = page
        .text
        .iter()
        .find(|block| block.text == "1.7.4 Files")
        .unwrap_or_else(|| panic!("missing repaired heading: {:?}", page.text));
    assert_eq!(heading.kind, BlockKind::Heading);
    let record = page.text_repair.as_ref().expect("repair record");
    assert_eq!(record.blocks.len(), 1);
    assert_eq!(record.blocks[0].block, heading.id);
    assert_eq!(record.blocks[0].original, "1.7.4Files");
    assert_eq!(record.blocks[0].repaired, "1.7.4 Files");
    assert_eq!(record.blocks[0].rules, vec![TextRepairRule::MissingSpace]);
}

#[test]
fn source_pdf_bytes_are_unchanged() {
    let fixture = build_styled_fixture(&[StyledRun::new(
        "Shared libraries.Near the middle",
        40.0,
        100.0,
        11.0,
        "helv",
    )]);
    let pdf_bytes = std::fs::read(fixture.path()).unwrap();
    let page = page_with(
        vec![block(
            1,
            "Shared libraries.Near the middle",
            BlockKind::Prose,
        )],
        Vec::new(),
    );
    let mut project = Project {
        version: PROJECT_VERSION,
        doc: document(page),
        settings: Settings::default(),
        ui: Default::default(),
        series: None,
        translation: None,
    };
    let before = write_bundle_bytes(&pdf_bytes, &project).unwrap();
    repair_page(&mut project.doc.pages[0]);
    let after = write_bundle_bytes(&pdf_bytes, &project).unwrap();

    let (before_pdf, _) = read_bundle_bytes(&before).unwrap();
    let (after_pdf, after_project) = read_bundle_bytes(&after).unwrap();
    assert_eq!(before_pdf, after_pdf);
    assert_eq!(after_pdf, pdf_bytes);
    assert!(after_project.doc.pages[0].text_repair.is_some());
}
