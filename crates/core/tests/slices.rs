use score2ebook_core::model::*;
use score2ebook_core::project::{
    Project, Settings, TranslationInfo, TranslationStatus, UiSettings, PROJECT_VERSION,
};
use score2ebook_core::series::{
    plan_slices, section_starts, series_id_for, sha256_hex, split_project, PageRange, SplitOptions,
};

fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
    Rect::new(x0, y0, x1, y1)
}

fn page(index: u32) -> Page {
    Page {
        index,
        size: (595.0, 842.0),
        kind: PageKind::Vector,
        columns: Vec::new(),
        text: vec![TextBlock {
            id: 1,
            rect: rect(40.0, 60.0, 300.0, 80.0),
            text: format!("page {index}"),
            kind: BlockKind::Prose,
            translation: None,
        }],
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

fn heading_page(index: u32, headings: &[&str]) -> Page {
    let mut page = page(index);
    page.text = headings
        .iter()
        .enumerate()
        .map(|(offset, text)| TextBlock {
            id: offset as u32 + 1,
            rect: rect(40.0, 40.0 + offset as f32 * 20.0, 300.0, 55.0),
            text: (*text).to_owned(),
            kind: BlockKind::Heading,
            translation: None,
        })
        .collect();
    page
}

fn doc_with_pages(page_count: u32, chapters: Vec<ChapterMark>) -> Document {
    Document {
        source: "book.pdf".to_owned(),
        meta: Meta {
            title: "Synthetic".to_owned(),
            author: None,
        },
        pages: (0..page_count).map(page).collect(),
        chapters,
    }
}

fn mark(page: u32, title: &str) -> ChapterMark {
    ChapterMark {
        page,
        title: title.to_owned(),
    }
}

fn project(doc: Document) -> Project {
    Project {
        version: PROJECT_VERSION,
        doc,
        settings: Settings::default(),
        ui: UiSettings::default(),
        series: None,
        translation: None,
    }
}

fn options(pages_per_slice: u32, count: Option<u32>) -> SplitOptions {
    SplitOptions {
        pages_per_slice,
        count,
        start_page: None,
        previous: None,
    }
}

fn run(
    doc: &Document,
    _total_pages: u32,
    options: &SplitOptions,
    now_ms: u64,
) -> Vec<score2ebook_core::series::SplitSlice> {
    let pdf = b"%PDF-1.4 synthetic";
    split_project(pdf, &project(doc.clone()), options, now_ms).unwrap()
}

#[test]
fn prefers_the_latest_section_start_within_the_budget() {
    let doc = doc_with_pages(200, vec![mark(0, "One"), mark(60, "Two"), mark(130, "Three")]);
    let plans = plan_slices(&doc, 200, &options(100, None), 1000).unwrap();

    assert_eq!(plans.len(), 3);
    assert_eq!((plans[0].index, plans[0].first_page, plans[0].last_page), (1, 0, 59));
    assert_eq!((plans[1].index, plans[1].first_page, plans[1].last_page), (2, 60, 129));
    assert_eq!((plans[2].index, plans[2].first_page, plans[2].last_page), (3, 130, 199));
    for plan in &plans {
        assert!(plan.overlap_previous.is_none());
        assert!(plan.overlap_next.is_none());
        let trailing = plan.trailing_section.as_ref().unwrap();
        assert!(!trailing.incomplete);
    }
    assert_eq!(plans[0].trailing_section.as_ref().unwrap().page, 0);
    assert_eq!(plans[0].trailing_section.as_ref().unwrap().title.as_deref(), Some("One"));
    assert_eq!(plans[1].trailing_section.as_ref().unwrap().page, 60);
    assert_eq!(plans[1].trailing_section.as_ref().unwrap().title.as_deref(), Some("Two"));
    assert_eq!(plans[2].trailing_section.as_ref().unwrap().page, 130);
    assert_eq!(plans[2].trailing_section.as_ref().unwrap().title.as_deref(), Some("Three"));

    let slices = run(&doc, 200, &options(100, None), 1000);
    let totals: Vec<Option<u32>> = slices.iter().map(|slice| slice.series.total).collect();
    assert_eq!(totals, vec![Some(3), Some(3), Some(3)]);
    let indices: Vec<u32> = slices.iter().map(|slice| slice.series.index).collect();
    assert_eq!(indices, vec![1, 2, 3]);
}

#[test]
fn early_section_start_does_not_collapse_the_first_slice() {
    // Zero-based page 64 corresponds to physical page 65. Starting at 56 with
    // a 60-page budget, the old candidate cut ended at 63 (8 pages).
    let doc = doc_with_pages(200, vec![mark(64, "Front Matter")]);
    let mut opts = options(60, Some(1));
    opts.start_page = Some(56);
    let plans = plan_slices(&doc, 200, &opts, 1000).unwrap();

    assert_eq!(plans.len(), 1);
    assert_eq!((plans[0].first_page, plans[0].last_page), (56, 115));
    assert_eq!(
        plans[0].overlap_next,
        Some(PageRange {
            first_page: 64,
            last_page: 115
        })
    );
    let trailing = plans[0].trailing_section.as_ref().unwrap();
    assert_eq!(trailing.page, 64);
    assert_eq!(trailing.title.as_deref(), Some("Front Matter"));
    assert!(trailing.incomplete);
}

#[test]
fn previous_continues_from_overlap_when_early_section_was_not_cut() {
    let doc = doc_with_pages(
        200,
        vec![mark(64, "Front Matter"), mark(150, "Chapter Two")],
    );
    let pdf = b"%PDF-1.4 synthetic";
    let source = project(doc);

    let mut first_options = options(60, Some(1));
    first_options.start_page = Some(56);
    let first = split_project(pdf, &source, &first_options, 100).unwrap();
    assert_eq!(first.len(), 1);
    let first = &first[0];
    assert_eq!((first.series.first_page, first.series.last_page), (56, 115));
    let overlap = PageRange {
        first_page: 64,
        last_page: 115,
    };
    assert_eq!(first.series.overlap_next, Some(overlap));

    let mut next_options = options(60, Some(1));
    next_options.previous = Some((pdf.to_vec(), first.project.clone()));
    let next = split_project(pdf, &source, &next_options, 200).unwrap();
    assert_eq!(next.len(), 1);
    let second = &next[0];
    assert_eq!(second.series.index, 2);
    assert_eq!(
        (second.series.first_page, second.series.last_page),
        (64, 149)
    );
    assert_eq!(second.series.overlap_previous, Some(overlap));
    assert!(second.series.overlap_next.is_none());
    let trailing = second.series.trailing_section.as_ref().unwrap();
    assert_eq!(trailing.page, 64);
    assert_eq!(trailing.title.as_deref(), Some("Front Matter"));
    assert!(!trailing.incomplete);
}

#[test]
fn hard_cut_records_trailing_section_and_overlap() {
    let doc = doc_with_pages(300, vec![mark(0, "Long"), mark(250, "Last")]);
    let plans = plan_slices(&doc, 300, &options(100, None), 1000).unwrap();

    assert_eq!(plans.len(), 3);
    assert_eq!((plans[0].index, plans[0].first_page, plans[0].last_page), (1, 0, 99));
    assert_eq!(
        plans[0].overlap_next,
        Some(score2ebook_core::series::PageRange {
            first_page: 0,
            last_page: 99
        })
    );
    let trailing = plans[0].trailing_section.as_ref().unwrap();
    assert_eq!(trailing.page, 0);
    assert_eq!(trailing.title.as_deref(), Some("Long"));
    assert!(trailing.incomplete);

    assert_eq!((plans[1].index, plans[1].first_page, plans[1].last_page), (2, 0, 249));
    assert_eq!(
        plans[1].overlap_previous,
        Some(score2ebook_core::series::PageRange {
            first_page: 0,
            last_page: 99
        })
    );
    assert!(plans[1].overlap_next.is_none());
    let trailing = plans[1].trailing_section.as_ref().unwrap();
    assert_eq!(trailing.page, 0);
    assert_eq!(trailing.title.as_deref(), Some("Long"));
    assert!(!trailing.incomplete);

    assert_eq!((plans[2].index, plans[2].first_page, plans[2].last_page), (3, 250, 299));
    assert!(plans[2].overlap_previous.is_none());
    assert!(plans[2].overlap_next.is_none());
    assert!(!plans[2].trailing_section.as_ref().unwrap().incomplete);
}

#[test]
fn no_section_marks_falls_back_to_page_budget_and_terminates() {
    let doc = doc_with_pages(250, Vec::new());
    let plans = plan_slices(&doc, 250, &options(100, None), 1000).unwrap();

    assert_eq!(plans.len(), 2);
    assert_eq!((plans[0].first_page, plans[0].last_page), (0, 99));
    assert_eq!(
        plans[0].overlap_next,
        Some(score2ebook_core::series::PageRange {
            first_page: 0,
            last_page: 99
        })
    );
    let trailing = plans[0].trailing_section.as_ref().unwrap();
    assert_eq!(trailing.page, 0);
    assert!(trailing.title.is_none());
    assert!(trailing.incomplete);

    assert_eq!((plans[1].first_page, plans[1].last_page), (0, 249));
    assert_eq!(plans[1].overlap_previous, plans[0].overlap_next);
    assert!(plans[1].overlap_next.is_none());
    assert!(!plans[1].trailing_section.as_ref().unwrap().incomplete);
}

#[test]
fn final_slice_and_single_slice_cases() {
    let doc = doc_with_pages(30, Vec::new());
    let slices = run(&doc, 30, &options(100, None), 1000);
    assert_eq!(slices.len(), 1);
    let series = &slices[0].series;
    assert_eq!(series.index, 1);
    assert_eq!(series.total, Some(1));
    assert_eq!((series.first_page, series.last_page), (0, 29));
    assert!(series.overlap_previous.is_none());
    assert!(series.overlap_next.is_none());
    let trailing = series.trailing_section.as_ref().unwrap();
    assert_eq!(trailing.page, 0);
    assert!(!trailing.incomplete);
}

#[test]
fn heading_fallback_uses_heading_blocks_when_chapters_empty() {
    let mut doc = doc_with_pages(10, Vec::new());
    doc.pages = vec![
        heading_page(0, &["Intro"]),
        page(1),
        page(2),
        heading_page(3, &["Second", "Part"]),
        page(4),
        page(5),
        page(6),
        page(7),
        page(8),
        page(9),
    ];
    let starts = section_starts(&doc, 0, 9);
    assert_eq!(
        starts,
        vec![mark(0, "Intro"), mark(3, "Second — Part")]
    );
}

#[test]
fn copying_preserves_pages_and_metadata() {
    let mut doc = Document {
        source: "book.pdf".to_owned(),
        meta: Meta {
            title: "Synthetic".to_owned(),
            author: Some("Tester".to_owned()),
        },
        pages: vec![
            page(0),
            page(2),
            page(3),
            page(4),
            page(5),
        ],
        chapters: vec![mark(0, "Zero"), mark(2, "Two"), mark(4, "Four")],
    };
    let rich = &mut doc.pages[1];
    rich.regions.push(Region {
        id: 4,
        kind: RegionKind::Figure,
        rect: rect(40.0, 200.0, 300.0, 300.0),
        system_ids: Vec::new(),
        caption: Some("Figure".to_owned()),
        source: RegionSource::Edited,
        angle_deg: Some(1.5),
        math: None,
    });
    rich.absorbed.push(TextBlock {
        id: 7,
        rect: rect(50.0, 210.0, 120.0, 225.0),
        text: "absorbed".to_owned(),
        kind: BlockKind::Prose,
        translation: None,
    });
    rich.absorbed_blocks = 1;
    rich.flow = Some(vec![
        FlowRef::Region { region: 4 },
        FlowRef::Text { block: 1 },
    ]);
    rich.findings.push(Finding {
        kind: FindingKind::PossibleFigure,
        detail: "detail".to_owned(),
    });
    rich.review = ReviewStatus::Resolved;
    rich.skew_deg = 0.5;
    rich.kind = PageKind::Scanned;
    rich.text[0].text = "translated".to_owned();
    rich.text[0].translation = Some(TextTranslation {
        language: "en".to_owned(),
        added: false,
        source_block: None,
    });
    rich.translation = Some(PageTranslation {
        status: PageTranslationStatus::Translated,
        updated_at: 77,
    });

    let mut source_project = project(doc);
    source_project.settings.target_width_px = 900;
    source_project.settings.language = "en".to_owned();
    source_project.ui.preset = Some("7".to_owned());
    source_project.translation = Some(TranslationInfo {
        source_language: "es".to_owned(),
        target_language: "en".to_owned(),
        source_bundle: Some("book-slice-01.S2E".to_owned()),
        status: TranslationStatus::InProgress,
        updated_at: 88,
    });

    let pdf = b"%PDF-1.4 synthetic contents";
    let mut options = options(2, None);
    options.start_page = Some(2);
    let slices = split_project(pdf, &source_project, &options, 500).unwrap();
    assert_eq!(slices.len(), 2);

    let slice = &slices[0];
    assert_eq!((slice.series.first_page, slice.series.last_page), (2, 3));
    assert_eq!(slice.series.index, 1);
    assert_eq!(slice.series.total, Some(2));
    assert_eq!(slice.series.id, series_id_for(&sha256_hex(pdf)));
    assert_eq!(slice.series.parent_bundle, "book.pdf");
    assert_eq!(slice.series.previous_bundle, None);
    assert_eq!(slice.series.source.sha256, sha256_hex(pdf));
    assert_eq!(slice.series.source.byte_size, pdf.len() as u64);
    assert_eq!(slice.series.source.total_pages, 6);

    let explicit = score2ebook_core::series::split_project_with_names(
        pdf,
        &source_project,
        &options,
        Some("book.S2E"),
        None,
        Some(8),
        500,
    )
    .unwrap();
    assert_eq!(explicit[0].series.source.total_pages, 8);
    assert_eq!(explicit[0].series.parent_bundle, "book.S2E");
    assert_eq!(
        explicit[1].series.previous_bundle.as_deref(),
        Some("book-slice-01.S2E")
    );

    assert_eq!(slices[1].project.doc.pages.iter().all(|page| page.index >= 4), true);
    assert_eq!(slice.series.language, "en");
    assert_eq!(slice.series.created_at, 500);
    assert_eq!(slice.series.updated_at, 500);

    assert_eq!(
        slice
            .project
            .doc
            .pages
            .iter()
            .map(|page| page.index)
            .collect::<Vec<_>>(),
        vec![2, 3]
    );
    assert_eq!(slice.project.doc.pages[0], source_project.doc.pages[1]);
    assert_eq!(slice.project.doc.pages[1], source_project.doc.pages[2]);
    assert_eq!(slice.project.doc.chapters, vec![mark(2, "Two")]);
    assert_eq!(slice.project.doc.source, "book.pdf");
    assert_eq!(slice.project.doc.meta, source_project.doc.meta);
    assert_eq!(slice.project.settings, source_project.settings);
    assert_eq!(slice.project.ui, source_project.ui);
    assert_eq!(slice.project.translation, source_project.translation);
    assert_eq!(slice.project.series.as_ref(), Some(&slice.series));

    let bundle = score2ebook_core::bundle::write_bundle_bytes(pdf, &slice.project).unwrap();
    let (back_pdf, _) = score2ebook_core::bundle::read_bundle_bytes(&bundle).unwrap();
    assert_eq!(back_pdf, pdf);
    assert!(slices[1].project.doc.pages.iter().all(|page| page.index >= 4));
    assert_eq!(slices[1].project.doc.chapters, vec![mark(4, "Four")]);
}

#[test]
fn slice_opening_on_a_heading_fallback_page_gets_a_chapter_mark() {
    let doc = Document {
        source: "book.pdf".to_owned(),
        meta: Meta {
            title: "Synthetic".to_owned(),
            author: None,
        },
        pages: vec![heading_page(0, &["Preface"]), page(1), page(2), page(3)],
        chapters: Vec::new(),
    };
    let mut options = options(2, None);
    options.start_page = Some(2);
    let plans = plan_slices(&doc, 4, &options, 1).unwrap();
    assert_eq!(plans[0].first_page, 2);
    // A mid-section page does not invent a mark.
    let slices = split_project(b"%PDF", &project(doc.clone()), &options, 1).unwrap();
    assert!(slices[0].project.doc.chapters.is_empty());

    let doc = Document {
        source: "book.pdf".to_owned(),
        meta: Meta {
            title: "Synthetic".to_owned(),
            author: None,
        },
        pages: vec![page(0), page(1), heading_page(2, &["Chapter Start"]), page(3)],
        chapters: Vec::new(),
    };
    let plans = plan_slices(&doc, 4, &options, 1).unwrap();
    assert_eq!(plans[0].first_page, 2);
    let slice = &split_project(b"%PDF", &project(doc), &options, 1).unwrap()[0];
    assert_eq!(
        slice.project.doc.chapters,
        vec![mark(2, "Chapter Start")]
    );
}

#[test]
fn book_slice_trailing_titles_match_heading_pages() {
    let mut pages = Vec::new();
    for index in 0..30 {
        let page = match index {
            0 => heading_page(index, &["Chapter 1"]),
            4 => heading_page(index, &["1.1 Files"]),
            12 => heading_page(index, &["Chapter 2"]),
            18 => heading_page(index, &["2.1 Paths"]),
            25 => heading_page(index, &["Chapter 3", "3.1 Intro"]),
            _ => page(index),
        };
        pages.push(page);
    }
    let doc = Document {
        source: "book.pdf".to_owned(),
        meta: Meta {
            title: "Synthetic".to_owned(),
            author: None,
        },
        pages,
        chapters: Vec::new(),
    };
    let mut source = project(doc.clone());
    source.settings.detection_mode = score2ebook_core::project::DetectionMode::Book;
    let pdf = b"%PDF-1.4 synthetic book";
    let slices = split_project(pdf, &source, &options(10, None), 1000).unwrap();
    assert_eq!(slices.len(), 5);

    let heading_text = |page_index: u32| -> String {
        doc.pages
            .iter()
            .find(|page| page.index == page_index)
            .unwrap()
            .text
            .iter()
            .filter(|block| block.kind == BlockKind::Heading)
            .map(|block| block.text.trim())
            .collect::<Vec<_>>()
            .join(" — ")
    };
    for slice in &slices {
        let trailing = slice.series.trailing_section.as_ref().unwrap();
        assert_eq!(
            trailing.title.as_deref(),
            Some(heading_text(trailing.page).as_str()),
            "slice {} trailing title",
            slice.series.index
        );
        assert!(!slice.project.doc.chapters.is_empty());
    }

    // Early cuts are ignored (page 4), the budget cut overlaps its trailing
    // section and completes it, then later cuts land on section starts.
    assert_eq!((slices[0].series.first_page, slices[0].series.last_page), (0, 9));
    assert_eq!(slices[0].series.trailing_section.as_ref().unwrap().page, 4);
    assert_eq!(
        slices[0].series.overlap_next,
        Some(PageRange {
            first_page: 4,
            last_page: 9
        })
    );
    assert_eq!(
        slices[1].series.overlap_previous,
        Some(PageRange {
            first_page: 4,
            last_page: 9
        })
    );
    assert_eq!((slices[1].series.first_page, slices[1].series.last_page), (4, 11));
    assert!(!slices[1].series.trailing_section.as_ref().unwrap().incomplete);
    assert_eq!((slices[2].series.first_page, slices[2].series.last_page), (12, 17));
    assert_eq!(
        slices[2].series.trailing_section.as_ref().unwrap().title.as_deref(),
        Some("Chapter 2")
    );
    assert_eq!((slices[3].series.first_page, slices[3].series.last_page), (18, 24));
    assert_eq!((slices[4].series.first_page, slices[4].series.last_page), (25, 29));
    assert_eq!(
        slices[4].series.trailing_section.as_ref().unwrap().title.as_deref(),
        Some("Chapter 3 — 3.1 Intro")
    );
}

#[test]
fn music_marks_and_outline_tests_unchanged() {
    let mut pages = Vec::new();
    for index in 0..6 {
        let page = match index {
            0 => heading_page(index, &["Chapter One"]),
            1 | 2 | 3 => heading_page(index, &["Running"]),
            4 => heading_page(index, &["Chapter Two"]),
            _ => page(index),
        };
        pages.push(page);
    }
    let doc = Document {
        source: "music.pdf".to_owned(),
        meta: Meta {
            title: "Synthetic".to_owned(),
            author: None,
        },
        pages,
        chapters: Vec::new(),
    };
    let mut source = project(doc);
    source.settings.detection_mode = score2ebook_core::project::DetectionMode::Music;
    let plan = plan_slices(&source.doc, 6, &options(3, None), 1000).unwrap();
    let titles: Vec<Option<String>> = plan
        .iter()
        .map(|plan| plan.trailing_section.as_ref().unwrap().title.clone())
        .collect();
    assert_eq!(
        titles,
        vec![
            Some("Chapter One".to_owned()),
            Some("Chapter One".to_owned()),
            Some("Chapter Two".to_owned()),
        ]
    );
    let slices = split_project(b"%PDF", &source, &options(3, None), 1000).unwrap();
    assert!(slices
        .iter()
        .all(|slice| slice.project.series.as_ref().unwrap().trailing_section.as_ref().unwrap().title.as_deref() != Some("Running")));
}

#[test]
fn count_and_previous_chain_progress() {
    let doc = doc_with_pages(250, Vec::new());
    let pdf = b"%PDF-1.4 synthetic";
    let source = project(doc.clone());
    let first = split_project(pdf, &source, &options(100, Some(1)), 100).unwrap();
    assert_eq!(first.len(), 1);
    let first = &first[0];
    assert_eq!(first.series.index, 1);
    assert_eq!(first.series.total, None);
    assert_eq!((first.series.first_page, first.series.last_page), (0, 99));
    assert_eq!(first.series.parent_bundle, "book.pdf");

    let mut next_options = options(100, None);
    next_options.previous = Some((pdf.to_vec(), first.project.clone()));
    let next = split_project(pdf, &source, &next_options, 200).unwrap();
    assert_eq!(next.len(), 1);
    let second = &next[0];
    assert_eq!(second.series.index, 2);
    assert_eq!(second.series.total, Some(2));
    assert_eq!((second.series.first_page, second.series.last_page), (0, 249));
    assert_eq!(
        second.series.overlap_previous,
        Some(score2ebook_core::series::PageRange {
            first_page: 0,
            last_page: 99
        })
    );
    assert_eq!(
        second.series.previous_bundle.as_deref(),
        Some("book-slice-01.S2E")
    );
    assert_eq!(second.series.parent_bundle, "book.pdf");
    assert_eq!(second.series.created_at, 100);
    assert_eq!(second.series.updated_at, 200);
    assert_eq!(second.series.id, first.series.id);

    // A section-start cut chains from previous.last_page + 1 when no overlap.
    let doc = doc_with_pages(200, vec![mark(0, "One"), mark(60, "Two"), mark(130, "Three")]);
    let source = project(doc.clone());
    let first = &split_project(pdf, &source, &options(100, Some(1)), 100).unwrap()[0];
    assert_eq!((first.series.first_page, first.series.last_page), (0, 59));
    assert!(first.series.overlap_next.is_none());
    let mut next_options = options(100, Some(1));
    next_options.previous = Some((pdf.to_vec(), first.project.clone()));
    let second = &split_project(pdf, &source, &next_options, 200).unwrap()[0];
    assert_eq!(second.series.index, 2);
    assert_eq!(second.series.total, None);
    assert_eq!((second.series.first_page, second.series.last_page), (60, 129));
    assert!(second.series.overlap_previous.is_none());
    assert_eq!(
        second.series.previous_bundle.as_deref(),
        Some("book-slice-01.S2E")
    );

    let mut wrong_pdf = options(100, None);
    wrong_pdf.previous = Some((b"%PDF other".to_vec(), first.project.clone()));
    let error = split_project(b"%PDF other", &source, &wrong_pdf, 300).unwrap_err();
    assert!(error.to_string().contains("does not match"), "{error}");

    let mut wrong_series = first.project.clone();
    wrong_series.series.as_mut().unwrap().id = "s2e-0000000000000000".to_owned();
    let mut bad_series = options(100, None);
    bad_series.previous = Some((pdf.to_vec(), wrong_series));
    let error = split_project(pdf, &source, &bad_series, 300).unwrap_err();
    assert!(error.to_string().contains("belongs to series"), "{error}");

    let mut no_series = first.project.clone();
    no_series.series = None;
    let mut bad_previous = options(100, None);
    bad_previous.previous = Some((pdf.to_vec(), no_series));
    let error = split_project(pdf, &source, &bad_previous, 300).unwrap_err();
    assert!(error.to_string().contains("not a slice bundle"), "{error}");
}

#[test]
fn splitting_a_slice_is_rejected() {
    let doc = doc_with_pages(10, Vec::new());
    let slices = run(&doc, 10, &options(5, None), 1);
    let error = split_project(
        b"%PDF-1.4 synthetic",
        &slices[0].project,
        &options(5, None),
        2,
    )
    .unwrap_err();
    let message = error.to_string();
    assert!(message.contains("already a slice of series"), "{message}");
    assert!(
        message.contains("merge it into a plain project before splitting again"),
        "{message}"
    );
}
