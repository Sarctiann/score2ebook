mod common;

use score2ebook_core::model::{ColorMode, PageKind};
use score2ebook_core::pdf::{Gray8, PdfDoc};
use score2ebook_core::pipeline::{build_epub, detect, detect_pages, render_page_crops, Options};
use score2ebook_core::render::Image;
use score2ebook_core::report;

#[test]
fn pipeline_on_two_staff_fixture_yields_one_region_and_prose() {
    let f = common::build_fixture(common::FixtureKind::WithChordsAndProse);
    let pdf = PdfDoc::open(f.path()).unwrap();
    let doc = detect(&pdf, &Options::default()).unwrap();
    assert_eq!(doc.pages[0].kind, PageKind::Vector);
    assert_eq!(doc.pages[0].regions.len(), 1);
    assert!(doc.pages[0].regions[0].caption.is_none());
    assert!(doc.pages[0].text.iter().any(|b| b.text.contains("musica")));
}

#[test]
fn prose_only_page_reports_no_regions_and_no_flag() {
    let f = common::build_fixture(common::FixtureKind::ProseOnly);
    let doc = detect(&PdfDoc::open(f.path()).unwrap(), &Options::default()).unwrap();
    assert!(doc.pages[0].regions.is_empty());
    assert!(report::summary(&doc).flags.is_empty());
}

#[test]
fn chord_symbol_never_survives_as_text() {
    let f = common::build_fixture(common::FixtureKind::WithChords);
    let doc = detect(&PdfDoc::open(f.path()).unwrap(), &Options::default()).unwrap();
    assert!(doc.pages[0].text.iter().all(|b| !b.text.contains("G-7")));
    assert_eq!(doc.pages[0].absorbed_blocks, 1);
}

#[test]
fn caption_is_attached_and_kept_as_text() {
    let f = common::build_fixture(common::FixtureKind::WithCaption);
    let doc = detect(&PdfDoc::open(f.path()).unwrap(), &Options::default()).unwrap();
    assert_eq!(
        doc.pages[0].regions[0].caption.as_deref(),
        Some("Ejemplo 3-31")
    );
    assert!(doc.pages[0]
        .text
        .iter()
        .any(|b| b.text.trim() == "Ejemplo 3-31"));
}

#[test]
fn repeated_headings_do_not_become_chapters() {
    use score2ebook_core::epub::ChapterItem;
    use score2ebook_core::model::{BlockKind, Document, Meta, Page, Rect, TextBlock};

    let heading = |text: &str, y: f32| TextBlock {
        id: 0,
        rect: Rect::new(40.0, y, 300.0, y + 10.0),
        text: text.to_owned(),
        kind: BlockKind::Heading,
        translation: None,
    };
    let paragraph = |text: &str, y: f32| TextBlock {
        id: 0,
        rect: Rect::new(40.0, y, 300.0, y + 10.0),
        text: text.to_owned(),
        kind: BlockKind::Prose,
        translation: None,
    };
    let page = |index: u32, blocks: Vec<TextBlock>| Page {
        index,
        size: (595.0, 842.0),
        kind: score2ebook_core::model::PageKind::Vector,
        columns: vec![Rect::new(40.0, 0.0, 555.0, 842.0)],
        text: blocks,
        systems: vec![],
        regions: vec![],
        absorbed_blocks: 0,
        absorbed: vec![],
        skew_deg: 0.0,
        findings: Vec::new(),
        review: score2ebook_core::model::ReviewStatus::Pending,
        flow: None,
        translation: None,
        text_repair: None,
    };

    let doc = Document {
        source: String::new(),
        meta: Meta {
            title: "Book".to_owned(),
            author: None,
        },
        pages: vec![
            page(0, vec![heading("chapter one", 30.0), paragraph("a", 60.0)]),
            page(
                1,
                vec![heading("running header", 30.0), paragraph("b", 60.0)],
            ),
            page(
                2,
                vec![heading("running header", 30.0), paragraph("c", 60.0)],
            ),
            page(
                3,
                vec![heading("running header", 30.0), paragraph("d", 60.0)],
            ),
            page(4, vec![heading("chapter two", 30.0), paragraph("e", 60.0)]),
        ],
        chapters: vec![],
    };

    let book = score2ebook_core::pipeline::build_epub(&doc, &[], "es").unwrap();
    let titles: Vec<_> = book.chapters.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(titles, vec!["chapter one", "chapter two"], "{titles:?}");

    let images = book
        .chapters
        .iter()
        .flat_map(|c| &c.items)
        .filter(|item| matches!(item, ChapterItem::Image { .. }))
        .count();
    assert_eq!(images, 0);
}

#[test]
fn build_epub_splits_at_marks_and_keeps_front_matter() {
    use score2ebook_core::epub::ChapterItem;
    use score2ebook_core::model::{
        BlockKind, ChapterMark, Document, Meta, Page, PageKind, Rect, TextBlock,
    };

    let prose = |text: &str, y: f32| TextBlock {
        id: 0,
        rect: Rect::new(40.0, y, 300.0, y + 10.0),
        text: text.to_owned(),
        kind: BlockKind::Prose,
        translation: None,
    };
    let heading = |text: &str| TextBlock {
        id: 0,
        rect: Rect::new(40.0, 30.0, 300.0, 52.0),
        text: text.to_owned(),
        kind: BlockKind::Heading,
        translation: None,
    };
    let page = |index: u32, blocks: Vec<TextBlock>| Page {
        index,
        size: (595.0, 842.0),
        kind: PageKind::Vector,
        columns: vec![],
        text: blocks,
        systems: vec![],
        regions: vec![],
        absorbed_blocks: 0,
        absorbed: vec![],
        skew_deg: 0.0,
        findings: Vec::new(),
        review: score2ebook_core::model::ReviewStatus::Pending,
        flow: None,
        translation: None,
        text_repair: None,
    };

    let doc = Document {
        source: String::new(),
        meta: Meta {
            title: "Book".to_owned(),
            author: None,
        },
        pages: vec![
            page(0, vec![prose("front", 60.0)]),
            page(1, vec![heading("One"), prose("a", 60.0)]),
            page(2, vec![heading("Two"), prose("b", 60.0)]),
        ],
        chapters: vec![
            ChapterMark {
                page: 1,
                title: "Mark One".to_owned(),
            },
            ChapterMark {
                page: 2,
                title: "Mark Two".to_owned(),
            },
        ],
    };

    let book = build_epub(&doc, &[], "es").unwrap();
    let titles: Vec<_> = book.chapters.iter().map(|c| c.title.as_str()).collect();
    assert_eq!(titles, vec!["Book", "Mark One", "Mark Two"]);

    let texts: Vec<_> = book
        .chapters
        .iter()
        .flat_map(|chapter| &chapter.items)
        .filter_map(|item| match item {
            ChapterItem::Paragraph { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, vec!["front", "a", "b"]);
}

#[test]
fn a_mark_on_page_zero_titles_the_first_chapter() {
    use score2ebook_core::model::{
        BlockKind, ChapterMark, Document, Meta, Page, PageKind, Rect, TextBlock,
    };

    let doc = Document {
        source: String::new(),
        meta: Meta {
            title: "Book".to_owned(),
            author: None,
        },
        pages: vec![Page {
            index: 0,
            size: (595.0, 842.0),
            kind: PageKind::Vector,
            columns: vec![],
            text: vec![TextBlock {
                id: 0,
                rect: Rect::new(40.0, 30.0, 300.0, 52.0),
                text: "One".to_owned(),
                kind: BlockKind::Heading,
                translation: None,
            }],
            systems: vec![],
            regions: vec![],
            absorbed_blocks: 0,
            absorbed: vec![],
            skew_deg: 0.0,
            findings: Vec::new(),
            review: score2ebook_core::model::ReviewStatus::Pending,
            flow: None,
            translation: None,
            text_repair: None,
        }],
        chapters: vec![ChapterMark {
            page: 0,
            title: "Mark".to_owned(),
        }],
    };

    let book = build_epub(&doc, &[], "es").unwrap();
    assert_eq!(book.chapters.len(), 1);
    assert_eq!(book.chapters[0].title, "Mark");
}

#[test]
fn running_headers_never_reach_the_epub() {
    use score2ebook_core::epub::ChapterItem;
    use score2ebook_core::model::{
        BlockKind, ChapterMark, Document, Meta, Page, PageKind, Rect, TextBlock,
    };

    let doc = Document {
        source: String::new(),
        meta: Meta {
            title: "Book".to_owned(),
            author: None,
        },
        pages: vec![Page {
            index: 0,
            size: (595.0, 842.0),
            kind: PageKind::Vector,
            columns: vec![],
            text: vec![
                TextBlock {
                    id: 0,
                    rect: Rect::new(40.0, 20.0, 300.0, 29.0),
                    text: "C A P I T U L O".to_owned(),
                    kind: BlockKind::RunningHeader,
                    translation: None,
                },
                TextBlock {
                    id: 0,
                    rect: Rect::new(40.0, 100.0, 300.0, 110.0),
                    text: "prose".to_owned(),
                    kind: BlockKind::Prose,
                    translation: None,
                },
            ],
            systems: vec![],
            regions: vec![],
            absorbed_blocks: 0,
            absorbed: vec![],
            skew_deg: 0.0,
            findings: Vec::new(),
            review: score2ebook_core::model::ReviewStatus::Pending,
            flow: None,
            translation: None,
            text_repair: None,
        }],
        chapters: vec![ChapterMark {
            page: 0,
            title: "One".to_owned(),
        }],
    };

    let book = build_epub(&doc, &[], "es").unwrap();
    assert_eq!(book.chapters[0].title, "One");
    let texts: Vec<_> = book
        .chapters
        .iter()
        .flat_map(|chapter| &chapter.items)
        .filter_map(|item| match item {
            ChapterItem::Paragraph { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, vec!["prose"]);
}

#[test]
fn a_scanned_page_yields_text_and_a_crop() {
    if !common::tesseract_has_spanish() {
        eprintln!("spa traineddata is not installed; skipping");
        return;
    }
    let f = common::build_scanned_fixture();
    let pdf = PdfDoc::open(f.path()).unwrap();
    let doc = detect(&pdf, &Options::default()).unwrap();
    let page = &doc.pages[0];
    assert_eq!(page.kind, PageKind::Scanned);
    assert!(!page.text.is_empty(), "no OCR text");
    assert!(!page.regions.is_empty(), "no staff regions");

    let crops = score2ebook_core::pipeline::render_all(&pdf, &doc, &Options::default()).unwrap();
    assert!(!crops.is_empty());
    assert_eq!(crops[0].1.width(), 1400);
}

#[test]
fn a_skewed_scan_is_deskewed_and_yields_regions() {
    if !common::tesseract_has_spanish() {
        return;
    }
    let f = common::build_skewed_scan_fixture(0.6);
    let doc = detect(&PdfDoc::open(f.path()).unwrap(), &Options::default()).unwrap();
    let skew = doc.pages[0].skew_deg;
    assert!(skew < -0.4 && skew > -0.8, "skew {skew}");
    assert!(!doc.pages[0].regions.is_empty(), "no regions after deskew");
    assert!(!doc.pages[0].text.is_empty(), "no OCR text after deskew");
}

#[test]
fn a_blank_scan_produces_no_text_and_no_region() {
    if !common::tesseract_has_spanish() {
        return;
    }
    let f = common::build_blank_scanned_fixture();
    let doc = detect(&PdfDoc::open(f.path()).unwrap(), &Options::default()).unwrap();
    assert_eq!(doc.pages[0].kind, PageKind::Scanned);
    assert!(doc.pages[0].text.is_empty());
    assert!(doc.pages[0].regions.is_empty());
}

#[test]
fn a_real_page_yields_one_clean_chapter_mark() {
    let f = common::build_fixture(common::FixtureKind::ChapterPage);
    let doc = detect(&PdfDoc::open(f.path()).unwrap(), &Options::default()).unwrap();
    assert_eq!(doc.chapters.len(), 1);
    assert_eq!(doc.chapters[0].title, "CAPÍTULO UNO");
}

#[test]
fn detect_pages_keeps_only_the_selection_and_original_indices() {
    let f = common::build_pages(5);
    let pdf = PdfDoc::open(f.path()).unwrap();
    let selection = score2ebook_core::selection::PageSelection::parse("2,4-5").unwrap();
    let doc = score2ebook_core::pipeline::detect_pages(&pdf, &Options::default(), Some(&selection))
        .unwrap();
    let indices: Vec<u32> = doc.pages.iter().map(|page| page.index).collect();
    assert_eq!(indices, vec![1, 3, 4]);
}

#[test]
fn render_all_yields_one_crop_per_region() {
    let f = common::build_fixture(common::FixtureKind::WithChords);
    let pdf = PdfDoc::open(f.path()).unwrap();
    let doc = detect(&pdf, &Options::default()).unwrap();
    let crops = score2ebook_core::pipeline::render_all(&pdf, &doc, &Options::default()).unwrap();
    assert_eq!(crops.len(), 1);
    assert_eq!(crops[0].1.width(), 1400);
}

#[test]
fn a_scanned_page_keeps_its_colour() {
    let f = common::build_colour_scan_fixture();
    let pdf = PdfDoc::open(f.path()).unwrap();
    let options = Options {
        color_mode: ColorMode::Srgb,
        ..Options::default()
    };
    let doc = detect_pages(&pdf, &options, None).unwrap();
    assert_eq!(doc.pages[0].kind, PageKind::Scanned);

    let crops = render_page_crops(&pdf, &doc.pages[0], &options).unwrap();
    let rgb = crops
        .iter()
        .find_map(|crop| match crop {
            Image::Rgb(rgb) => Some(rgb),
            Image::Gray(_) => None,
        })
        .expect("a colour crop");
    assert!(
        rgb.data
            .chunks_exact(3)
            .any(|px| px[0] > 150 && px[1] < 90 && px[2] < 90),
        "the scan lost its colour"
    );
}

#[test]
fn a_scanned_page_stays_gray_by_default() {
    let f = common::build_colour_scan_fixture();
    let pdf = PdfDoc::open(f.path()).unwrap();
    let options = Options::default();
    let doc = detect_pages(&pdf, &options, None).unwrap();
    let crops = render_page_crops(&pdf, &doc.pages[0], &options).unwrap();
    assert!(crops.iter().all(|crop| matches!(crop, Image::Gray(_))));
}

#[test]
fn prose_beside_a_system_becomes_a_note() {
    let f = common::build_fixture(common::FixtureKind::StaffWithSideNote);
    let pdf = PdfDoc::open(f.path()).unwrap();
    let document = detect_pages(&pdf, &Options::default(), None).unwrap();
    let page = &document.pages[0];
    let note = page
        .text
        .iter()
        .find(|block| block.text.contains("Nota al margen"))
        .expect("the side note survived");
    assert_eq!(note.kind, score2ebook_core::model::BlockKind::Note);

    let word = page
        .text
        .iter()
        .find(|block| block.text.trim() == "mayor")
        .expect("the stray word survived");
    assert_eq!(word.kind, score2ebook_core::model::BlockKind::Prose);
}

#[test]
fn the_first_page_of_a_book_becomes_one_image() {
    let f = common::build_pages(2);
    let pdf = PdfDoc::open(f.path()).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let cover = &doc.pages[0];

    assert_eq!(cover.regions.len(), 1);
    assert_eq!(
        cover.regions[0].kind,
        score2ebook_core::model::RegionKind::Figure
    );
    assert_eq!(
        cover.regions[0].rect,
        score2ebook_core::model::Rect::new(0.0, 0.0, cover.size.0, cover.size.1)
    );
    assert!(cover.text.is_empty(), "the cover is an image, not text");
}

#[test]
fn a_cover_absorbs_text_outside_the_page_box() {
    let f = common::build_cover_with_bleed();
    let pdf = PdfDoc::open(f.path()).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let cover = &doc.pages[0];

    assert!(
        cover.text.is_empty(),
        "no text survives on the cover, even blocks placed off the page"
    );
    assert!(
        cover
            .absorbed
            .iter()
            .any(|block| block.text.contains("bleed text")),
        "the off-page block is kept for audit in absorbed"
    );
}

fn wide_rows(gray: &Gray8) -> usize {
    (0..gray.height)
        .filter(|&y| {
            let ink = (0..gray.width)
                .filter(|&x| gray.data[(y * gray.width + x) as usize] < 128)
                .count();
            ink as u32 > gray.width * 3 / 4
        })
        .count()
}

#[test]
fn a_locally_tilted_scanned_staff_is_leveled_in_the_crop() {
    let f = common::build_tilted_staff_scan_fixture(0.5);
    let pdf = PdfDoc::open(f.path()).unwrap();
    let doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let page = &doc.pages[0];
    assert!(
        page.skew_deg.abs() < 0.6,
        "the page itself is straight: {}",
        page.skew_deg
    );
    assert!(!page.regions.is_empty(), "the staff was detected");
    let crops = render_page_crops(&pdf, page, &Options::default()).unwrap();
    let level = crops.iter().any(|crop| match crop {
        Image::Gray(gray) => wide_rows(gray) >= 3,
        Image::Rgb(_) => false,
    });
    assert!(level, "no crop is level");
}

#[test]
fn streaming_detection_calls_back_once_per_page_in_order() {
    let f = common::build_pages(3);
    let pdf = PdfDoc::open(f.path()).unwrap();
    let mut seen = Vec::new();
    let streamed = score2ebook_core::pipeline::detect_pages_streaming(
        &pdf,
        &Options::default(),
        None,
        &mut |page| seen.push(page.index),
    )
    .unwrap();
    assert_eq!(seen, vec![0, 1, 2]);
    let batch = detect_pages(&pdf, &Options::default(), None).unwrap();
    assert_eq!(streamed.pages.len(), batch.pages.len());
    assert_eq!(
        streamed
            .pages
            .iter()
            .map(|p| p.regions.len())
            .collect::<Vec<_>>(),
        batch
            .pages
            .iter()
            .map(|p| p.regions.len())
            .collect::<Vec<_>>()
    );
}

#[test]
fn each_region_references_its_own_system() {
    let f = common::build_fixture(common::FixtureKind::TwoStaves);
    let pdf = PdfDoc::open(f.path()).unwrap();
    let options = Options {
        screen_px_height: 100,
        ..Options::default()
    };
    let doc = detect_pages(&pdf, &options, None).unwrap();
    let ids: Vec<u32> = doc.pages[0]
        .regions
        .iter()
        .flat_map(|region| region.system_ids.clone())
        .collect();
    assert_eq!(ids, vec![0, 1], "{ids:?}");
}

#[test]
fn a_manual_angle_overrides_the_detected_one() {
    let f = common::build_tilted_staff_scan_fixture(1.0);
    let pdf = PdfDoc::open(f.path()).unwrap();
    let mut doc = detect_pages(&pdf, &Options::default(), None).unwrap();
    let page = &mut doc.pages[0];
    let region = page
        .regions
        .iter_mut()
        .max_by(|a, b| a.rect.width().total_cmp(&b.rect.width()))
        .unwrap();
    region.angle_deg = Some(0.0);
    let crops = render_page_crops(&pdf, page, &Options::default()).unwrap();
    let level = crops.iter().any(|crop| match crop {
        Image::Gray(gray) => wide_rows(gray) >= 3,
        Image::Rgb(_) => false,
    });
    assert!(!level, "the manual angle must win over the automatic one");
}

/// Builds a one-page book with one region and returns the alt text of its image.
fn region_alt(
    kind: score2ebook_core::model::RegionKind,
    caption: Option<&str>,
    language: &str,
) -> String {
    use score2ebook_core::epub::ChapterItem;
    use score2ebook_core::model::*;

    let region = Region {
        id: 1,
        kind,
        rect: Rect::new(40.0, 40.0, 300.0, 200.0),
        system_ids: Vec::new(),
        caption: caption.map(str::to_owned),
        source: RegionSource::Auto,
        angle_deg: None,
        math: None,
    };
    let page = Page {
        index: 0,
        size: (595.0, 842.0),
        kind: PageKind::Vector,
        columns: Vec::new(),
        text: Vec::new(),
        systems: Vec::new(),
        regions: vec![region],
        absorbed_blocks: 0,
        absorbed: Vec::new(),
        skew_deg: 0.0,
        findings: Vec::new(),
        review: ReviewStatus::Pending,
        flow: None,
        translation: None,
        text_repair: None,
    };
    let doc = Document {
        source: String::new(),
        meta: Meta {
            title: "Book".to_owned(),
            author: None,
        },
        pages: vec![page],
        chapters: Vec::new(),
    };
    let crop = (
        0u32,
        Image::Gray(Gray8 {
            width: 2,
            height: 2,
            data: vec![0, 255, 255, 0],
        }),
    );
    let book = build_epub(&doc, &[crop], language).unwrap();
    book.chapters
        .iter()
        .flat_map(|chapter| &chapter.items)
        .find_map(|item| match item {
            ChapterItem::Image { alt, .. } => Some(alt.clone()),
            _ => None,
        })
        .expect("the region should become an image")
}

#[test]
fn a_figure_takes_its_caption_as_alt_text() {
    assert_eq!(
        region_alt(
            score2ebook_core::model::RegionKind::Figure,
            Some("Ejemplo 3-31"),
            "es"
        ),
        "Ejemplo 3-31"
    );
}

#[test]
fn a_figure_without_a_caption_is_labelled_in_the_book_language() {
    use score2ebook_core::model::RegionKind;
    assert_eq!(region_alt(RegionKind::Figure, None, "es"), "Figura");
    assert_eq!(region_alt(RegionKind::Figure, None, "en"), "Figure");
    assert_eq!(region_alt(RegionKind::Score, None, "es"), "Sistema musical");
    assert_eq!(region_alt(RegionKind::Score, None, "pt-BR"), "Music staff");
}
