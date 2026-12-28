use std::io::Read;

use score2ebook_core::bundle::{read_bundle_bytes, write_bundle_bytes};
use score2ebook_core::epub::ChapterItem;
use score2ebook_core::model::{
    BlockKind, ChapterMark, Document, FindingKind, MathInfo, Meta, Page, PageKind, PageTextRepair,
    Rect, Region, RegionKind, RegionSource, RepairedText, ReviewStatus, TextBlock, TextRepairRule,
};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{
    build_epub, detect_pages, detect_pages_resolved, detect_pages_streaming, figure_alt, Options,
};
use score2ebook_core::project::{DetectionMode, Project, Settings, PROJECT_VERSION};
use score2ebook_testkit::{build_fixture, build_pages, FixtureKind};

fn page_with(region: Option<Region>) -> Page {
    Page {
        index: 0,
        size: (595.0, 842.0),
        kind: PageKind::Vector,
        columns: Vec::new(),
        text: Vec::new(),
        systems: Vec::new(),
        regions: region.into_iter().collect(),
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

#[test]
fn old_project_json_loads_new_defaults() {
    let raw = br#"{
        "version": 1,
        "doc": {
            "source": "",
            "meta": {"title": "T", "author": null},
            "pages": [{
                "index": 0,
                "size": [595.0, 842.0],
                "kind": "vector",
                "columns": [],
                "text": [],
                "systems": [],
                "regions": [{
                    "id": 1,
                    "rect": {"x0": 1.0, "y0": 2.0, "x1": 3.0, "y1": 4.0},
                    "system_ids": [],
                    "caption": null,
                    "source": "auto"
                }],
                "absorbed_blocks": 0
            }]
        }
    }"#;
    let project = Project::from_bytes(raw).unwrap();
    assert_eq!(PROJECT_VERSION, 1);
    assert_eq!(project.version, 1);
    assert_eq!(project.settings.detection_mode, DetectionMode::Auto);
    assert_eq!(Settings::default().detection_mode, DetectionMode::Auto);
    assert!(project.doc.pages[0].text_repair.is_none());
    assert!(project.doc.pages[0].regions[0].math.is_none());
}

#[test]
fn new_fields_round_trip() {
    let project = Project {
        version: PROJECT_VERSION,
        doc: Document {
            source: "synthetic.pdf".to_owned(),
            meta: Meta {
                title: "Synthetic".to_owned(),
                author: None,
            },
            pages: vec![Page {
                index: 0,
                size: (595.0, 842.0),
                kind: PageKind::Vector,
                columns: Vec::new(),
                text: vec![TextBlock {
                    id: 1,
                    rect: Rect::new(40.0, 60.0, 300.0, 100.0),
                    text: "let x = 1;\n    let y = 2;".to_owned(),
                    kind: BlockKind::Code,
                    translation: None,
                }],
                systems: Vec::new(),
                regions: vec![Region {
                    id: 1,
                    kind: RegionKind::Formula,
                    rect: Rect::new(100.0, 200.0, 400.0, 240.0),
                    system_ids: Vec::new(),
                    caption: None,
                    source: RegionSource::Auto,
                    angle_deg: None,
                    math: Some(MathInfo {
                        display: true,
                        latex: None,
                    }),
                }],
                absorbed_blocks: 0,
                absorbed: Vec::new(),
                skew_deg: 0.0,
                findings: Vec::new(),
                review: ReviewStatus::Pending,
                flow: None,
                translation: None,
                text_repair: Some(PageTextRepair {
                    version: 1,
                    blocks: vec![RepairedText {
                        block: 2,
                        original: "libraries.Near".to_owned(),
                        repaired: "libraries. Near".to_owned(),
                        rules: vec![TextRepairRule::MissingSpace, TextRepairRule::Ligature],
                    }],
                }),
            }],
            chapters: vec![ChapterMark {
                page: 0,
                title: "Chapter".to_owned(),
            }],
        },
        settings: Settings {
            detection_mode: DetectionMode::Book,
            ..Settings::default()
        },
        ui: Default::default(),
        series: None,
        translation: None,
    };

    let bytes = write_bundle_bytes(b"%PDF-1.4 synthetic", &project).unwrap();
    let (pdf, back) = read_bundle_bytes(&bytes).unwrap();
    assert_eq!(pdf, b"%PDF-1.4 synthetic");
    assert_eq!(back, project);

    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    let mut manifest = String::new();
    zip.by_name("manifest.json")
        .unwrap()
        .read_to_string(&mut manifest)
        .unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    assert_eq!(
        manifest,
        serde_json::json!({"format": "score2ebook-project", "version": 1})
    );
}

#[test]
fn auto_resolves_synthetic_music_and_book() {
    let music = build_fixture(FixtureKind::MusicStaves);
    let pdf = PdfDoc::open(music.path()).unwrap();
    assert_eq!(
        score2ebook_core::pipeline::resolve_detection_mode(&pdf, None, DetectionMode::Auto)
            .unwrap(),
        DetectionMode::Music
    );
    assert_eq!(
        score2ebook_core::pipeline::resolve_detection_mode(&pdf, None, DetectionMode::Book)
            .unwrap(),
        DetectionMode::Book
    );

    let book = build_fixture(FixtureKind::BookProse);
    let pdf = PdfDoc::open(book.path()).unwrap();
    assert_eq!(
        score2ebook_core::pipeline::resolve_detection_mode(&pdf, None, DetectionMode::Auto)
            .unwrap(),
        DetectionMode::Book
    );
    assert_eq!(
        score2ebook_core::pipeline::resolve_detection_mode(&pdf, None, DetectionMode::Music)
            .unwrap(),
        DetectionMode::Music
    );
}

#[test]
fn book_mode_skips_score_detection_and_music_findings() {
    let book = build_fixture(FixtureKind::BookProse);
    let pdf = PdfDoc::open(book.path()).unwrap();
    let options = Options {
        detection_mode: DetectionMode::Book,
        ..Options::default()
    };
    let detected = detect_pages_resolved(&pdf, &options, None, &mut |_| {}).unwrap();
    assert_eq!(detected.mode, DetectionMode::Book);
    let page = &detected.doc.pages[0];
    assert!(page
        .regions
        .iter()
        .all(|region| region.kind != RegionKind::Score));
    assert!(!page.findings.iter().any(|finding| matches!(
        finding.kind,
        FindingKind::NotationOutsideRegion
            | FindingKind::RegionAspectOutlier
            | FindingKind::ZeroRegions
    )));

    let music = build_fixture(FixtureKind::MusicStaves);
    let pdf = PdfDoc::open(music.path()).unwrap();
    let options = Options {
        detection_mode: DetectionMode::Music,
        ..Options::default()
    };
    let detected = detect_pages_resolved(&pdf, &options, None, &mut |_| {}).unwrap();
    assert_eq!(detected.mode, DetectionMode::Music);
    assert!(!detected.doc.pages[0].regions.is_empty());
    assert!(detected.doc.pages[0]
        .regions
        .iter()
        .all(|region| region.kind == RegionKind::Score));
}

#[test]
fn detect_pages_streaming_still_reports_pages() {
    let fixture = build_pages(3);
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    let mut seen = Vec::new();
    let streamed = detect_pages_streaming(&pdf, &Options::default(), None, &mut |page| {
        seen.push(page.index)
    })
    .unwrap();
    assert_eq!(seen, vec![0, 1, 2]);
    let batch = detect_pages(&pdf, &Options::default(), None).unwrap();
    assert_eq!(streamed.pages.len(), batch.pages.len());
    assert_eq!(streamed.chapters, batch.chapters);
}

#[test]
fn chapter_item_code_escapes_preformatted_text() {
    let doc = Document {
        source: "synthetic.pdf".to_owned(),
        meta: Meta {
            title: "Synthetic".to_owned(),
            author: None,
        },
        pages: vec![Page {
            text: vec![TextBlock {
                id: 1,
                rect: Rect::new(40.0, 60.0, 400.0, 120.0),
                text: "if a < b && c > d {\n    return x;\n}".to_owned(),
                kind: BlockKind::Code,
                translation: None,
            }],
            ..page_with(None)
        }],
        chapters: Vec::new(),
    };

    let book = build_epub(&doc, &[], "es").unwrap();
    let code = book
        .chapters
        .iter()
        .flat_map(|chapter| &chapter.items)
        .find_map(|item| match item {
            ChapterItem::Code { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .expect("code item");
    assert_eq!(code, "if a < b && c > d {\n    return x;\n}");
    let html = score2ebook_core::epub::chapter_xhtml(&book.chapters[0], "es");
    assert!(
        html.contains(
            "<pre><code>if a &lt; b &amp;&amp; c &gt; d {\n    return x;\n}</code></pre>"
        ),
        "{html}"
    );

    let formula = Region {
        id: 1,
        kind: RegionKind::Formula,
        rect: Rect::new(0.0, 0.0, 100.0, 30.0),
        system_ids: Vec::new(),
        caption: None,
        source: RegionSource::Auto,
        angle_deg: None,
        math: Some(MathInfo {
            display: true,
            latex: None,
        }),
    };
    assert_eq!(figure_alt(&formula, "en"), "Formula");
    assert_eq!(figure_alt(&formula, "es"), "Fórmula");
}
