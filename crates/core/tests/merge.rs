use score2ebook_core::model::*;
use score2ebook_core::project::{
    Project, Settings, TranslationInfo, TranslationStatus, UiSettings, PROJECT_VERSION,
};
use score2ebook_core::series::{
    merge_slices, sha256_hex, split_project, MergeConflict, MergeOptions, SplitOptions,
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
        regions: vec![Region {
            id: 1,
            kind: RegionKind::Score,
            rect: rect(40.0, 200.0, 300.0, 240.0),
            system_ids: Vec::new(),
            caption: None,
            source: RegionSource::Auto,
            angle_deg: None,
            math: None,
        }],
        absorbed_blocks: 0,
        absorbed: Vec::new(),
        skew_deg: 0.0,
        findings: vec![Finding {
            kind: FindingKind::PossibleFigure,
            detail: format!("finding {index}"),
        }],
        review: ReviewStatus::Visited,
        flow: None,
        translation: None,
        text_repair: None,
    }
}

fn mark(page: u32, title: &str) -> ChapterMark {
    ChapterMark {
        page,
        title: title.to_owned(),
    }
}

fn document(page_count: u32, chapters: Vec<ChapterMark>) -> Document {
    Document {
        source: "book.pdf".to_owned(),
        meta: Meta {
            title: "Synthetic".to_owned(),
            author: Some("Tester".to_owned()),
        },
        pages: (0..page_count).map(page).collect(),
        chapters,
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

fn options(pages_per_slice: u32) -> SplitOptions {
    SplitOptions {
        pages_per_slice,
        count: None,
        start_page: None,
        previous: None,
    }
}

fn non_overlapping_slices() -> (Vec<u8>, Vec<Project>) {
    let pdf = b"%PDF-1.4 synthetic".to_vec();
    let doc = document(6, vec![mark(0, "One"), mark(2, "Two"), mark(4, "Three")]);
    let source = project(doc);
    let slices = split_project(&pdf, &source, &options(2), 100).unwrap();
    assert_eq!(slices.len(), 3);
    (pdf, slices.into_iter().map(|slice| slice.project).collect())
}

fn overlapping_slices() -> (Vec<u8>, Vec<Project>) {
    let pdf = b"%PDF-1.4 synthetic".to_vec();
    let doc = document(4, Vec::new());
    let source = project(doc);
    let slices = split_project(&pdf, &source, &options(2), 100).unwrap();
    assert_eq!(slices.len(), 2);
    assert_eq!((slices[0].series.first_page, slices[0].series.last_page), (0, 1));
    assert_eq!((slices[1].series.first_page, slices[1].series.last_page), (0, 3));
    (pdf, slices.into_iter().map(|slice| slice.project).collect())
}

fn files(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("slice-{}.S2E", index + 1)).collect()
}

#[test]
fn merges_ordered_slices_and_dedups_identical_overlaps() {
    let (pdf, slices) = overlapping_slices();
    let source_pages = slices[0].doc.pages[0].clone();
    let out_of_order = vec![
        (pdf.clone(), slices[1].clone()),
        (pdf.clone(), slices[0].clone()),
    ];
    let files = vec!["second.S2E".to_owned(), "first.S2E".to_owned()];

    let outcome = merge_slices(out_of_order, &files, &MergeOptions::default(), 500).unwrap();

    assert_eq!(outcome.pdf, pdf);
    assert!(outcome.project.series.is_none());
    assert_eq!(outcome.project.version, PROJECT_VERSION);
    assert_eq!(
        outcome
            .project
            .doc
            .pages
            .iter()
            .map(|page| page.index)
            .collect::<Vec<_>>(),
        vec![0, 1, 2, 3]
    );
    assert_eq!(outcome.project.doc.pages[0], source_pages);
    assert_eq!(
        outcome.project.doc.pages[0].text[0].text,
        source_pages.text[0].text
    );
    assert_eq!(outcome.project.doc.meta, slices[0].doc.meta);
    assert_eq!(outcome.project.doc.source, slices[0].doc.source);
    assert!(outcome.warnings.is_empty(), "{:?}", outcome.warnings);
}

#[test]
fn divergent_overlap_errors_by_default_and_respects_policies() {
    let (pdf, slices) = overlapping_slices();
    let files = files(2);

    let mut text_changed = slices.clone();
    text_changed[1].doc.pages[0].text[0].text = "changed".to_owned();
    let error = merge_slices(
        vec![(pdf.clone(), text_changed[0].clone()), (pdf.clone(), text_changed[1].clone())],
        &files,
        &MergeOptions::default(),
        1,
    )
    .unwrap_err();
    let message = error.to_string();
    assert!(message.contains("overlapping page 0 differs between slice 1 and slice 2"), "{message}");
    assert!(message.contains("--on-conflict first"), "{message}");
    assert!(message.contains("--on-conflict last"), "{message}");

    let default_keep = merge_slices(
        vec![(pdf.clone(), text_changed[0].clone()), (pdf.clone(), text_changed[1].clone())],
        &files,
        &MergeOptions {
            force: false,
            on_conflict: MergeConflict::First,
        },
        1,
    )
    .unwrap();
    assert_eq!(default_keep.project.doc.pages[0].text[0].text, "page 0");
    assert!(default_keep
        .warnings
        .iter()
        .any(|warning| warning == "warning: overlap conflict on page 0: keeping slice 1 copy"));

    let last_keep = merge_slices(
        vec![(pdf.clone(), text_changed[0].clone()), (pdf.clone(), text_changed[1].clone())],
        &files,
        &MergeOptions {
            force: false,
            on_conflict: MergeConflict::Last,
        },
        1,
    )
    .unwrap();
    assert_eq!(last_keep.project.doc.pages[0].text[0].text, "changed");
    assert!(last_keep
        .warnings
        .iter()
        .any(|warning| warning == "warning: overlap conflict on page 0: keeping slice 2 copy"));

    // A review or region difference on an overlap page is a conflict too.
    let mut review_changed = slices.clone();
    review_changed[1].doc.pages[1].review = ReviewStatus::Resolved;
    let error = merge_slices(
        vec![(pdf.clone(), review_changed[0].clone()), (pdf.clone(), review_changed[1].clone())],
        &files,
        &MergeOptions::default(),
        1,
    )
    .unwrap_err();
    assert!(error.to_string().contains("overlapping page 1"), "{error}");

    let mut region_changed = slices;
    region_changed[1].doc.pages[1].regions[0].rect = rect(50.0, 200.0, 300.0, 240.0);
    let error = merge_slices(
        vec![(pdf.clone(), region_changed[0].clone()), (pdf, region_changed[1].clone())],
        &files,
        &MergeOptions::default(),
        1,
    )
    .unwrap_err();
    assert!(error.to_string().contains("overlapping page 1"), "{error}");
}

#[test]
fn source_pdf_mismatch_warns_and_requires_force() {
    let (first_pdf, slices) = non_overlapping_slices();
    let second_pdf = b"%PDF-1.4 different".to_vec();
    let sha_first = sha256_hex(&first_pdf);
    let sha_second = sha256_hex(&second_pdf);
    let files = vec!["a.S2E".to_owned(), "b.S2E".to_owned()];
    let inputs = vec![
        (first_pdf.clone(), slices[0].clone()),
        (second_pdf.clone(), slices[1].clone()),
    ];

    let error = merge_slices(inputs.clone(), &files, &MergeOptions::default(), 10).unwrap_err();
    let message = error.to_string();
    let warning = format!(
        "warning: source PDF differs between a.S2E (sha256 {sha_first}) and b.S2E (sha256 {sha_second})"
    );
    assert!(message.contains(&warning), "{message}");
    assert!(
        message.contains("source PDF mismatch; pass --force to merge with the first slice PDF"),
        "{message}"
    );

    let outcome = merge_slices(
        inputs,
        &files,
        &MergeOptions {
            force: true,
            on_conflict: MergeConflict::Error,
        },
        10,
    )
    .unwrap();
    assert_eq!(outcome.pdf, first_pdf);
    assert!(outcome.warnings.iter().any(|line| line == &warning));
    assert_eq!(outcome.project.doc.pages.len(), 4);

    // With force, the first slice's PDF still has to cover the merged range.
    let mut too_short = slices[0].clone();
    too_short.series.as_mut().unwrap().source.total_pages = 3;
    let error = merge_slices(
        vec![(first_pdf.clone(), too_short), (first_pdf, slices[1].clone())],
        &files,
        &MergeOptions {
            force: true,
            on_conflict: MergeConflict::Error,
        },
        10,
    )
    .unwrap_err();
    assert!(error.to_string().contains("source PDF"), "{error}");
}

#[test]
fn rejects_non_slices_different_series_languages_and_translation_mix() {
    let (pdf, slices) = non_overlapping_slices();
    let files = files(2);

    let mut plain = slices[0].clone();
    plain.series = None;
    let error = merge_slices(
        vec![(pdf.clone(), plain), (pdf.clone(), slices[1].clone())],
        &files,
        &MergeOptions::default(),
        1,
    )
    .unwrap_err();
    let message = error.to_string();
    assert!(
        message.contains("is not a slice bundle (no series metadata); merge expects bundles created by s2e split"),
        "{message}"
    );

    let mut other_series = slices.clone();
    other_series[1].series.as_mut().unwrap().id = "s2e-ffffffffffffffff".to_owned();
    let error = merge_slices(
        vec![(pdf.clone(), other_series[0].clone()), (pdf.clone(), other_series[1].clone())],
        &files,
        &MergeOptions::default(),
        1,
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("slices belong to different series"),
        "{error}"
    );

    let mut other_language = slices.clone();
    other_language[1].series.as_mut().unwrap().language = "en".to_owned();
    other_language[1].settings.language = "en".to_owned();
    let error = merge_slices(
        vec![(pdf.clone(), other_language[0].clone()), (pdf.clone(), other_language[1].clone())],
        &files,
        &MergeOptions::default(),
        1,
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("slices have different languages (es and en)"),
        "{error}"
    );

    let mut translated = slices.clone();
    let translation = TranslationInfo {
        source_language: "es".to_owned(),
        target_language: "en".to_owned(),
        source_bundle: Some("book-slice-01.S2E".to_owned()),
        status: TranslationStatus::InProgress,
        updated_at: 5,
    };
    translated[0].translation = Some(translation);
    translated[0].settings.language = "en".to_owned();
    translated[0].series.as_mut().unwrap().language = "en".to_owned();
    translated[1].settings.language = "en".to_owned();
    translated[1].series.as_mut().unwrap().language = "en".to_owned();
    let error = merge_slices(
        vec![(pdf.clone(), translated[0].clone()), (pdf, translated[1].clone())],
        &files,
        &MergeOptions::default(),
        1,
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("cannot merge translated and untranslated slices"),
        "{error}"
    );
}

#[test]
fn rejects_duplicate_index_and_page_gaps() {
    let (pdf, slices) = non_overlapping_slices();
    let files = files(2);

    let mut duplicate = slices.clone();
    duplicate[1].series.as_mut().unwrap().index = 1;
    let error = merge_slices(
        vec![(pdf.clone(), duplicate[0].clone()), (pdf.clone(), duplicate[1].clone())],
        &files,
        &MergeOptions::default(),
        1,
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("duplicate slice index 1 in slice-2.S2E"),
        "{error}"
    );

    let gap_project = slices[0].clone();
    let mut gap = slices[2].clone();
    gap.series.as_mut().unwrap().index = 2;
    let gap_files = vec!["first.S2E".to_owned(), "second.S2E".to_owned()];
    let error = merge_slices(
        vec![(pdf.clone(), gap_project), (pdf, gap)],
        &gap_files,
        &MergeOptions::default(),
        1,
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("slices leave a gap between pages 1 and 4"),
        "{error}"
    );
}

#[test]
fn merges_chapters_and_resolves_chapter_conflict() {
    let (pdf, slices) = non_overlapping_slices();
    let files = files(3);
    let outcome = merge_slices(
        slices
            .iter()
            .cloned()
            .map(|project| (pdf.clone(), project))
            .collect(),
        &files,
        &MergeOptions::default(),
        1,
    )
    .unwrap();
    assert_eq!(
        outcome.project.doc.chapters,
        vec![mark(0, "One"), mark(2, "Two"), mark(4, "Three")]
    );

    let (pdf, overlap) = overlapping_slices();
    let mut same = overlap.clone();
    same[0].doc.chapters = vec![mark(0, "Same")];
    same[1].doc.chapters = vec![mark(0, "Same")];
    let outcome = merge_slices(
        vec![(pdf.clone(), same[0].clone()), (pdf.clone(), same[1].clone())],
        &files[..2],
        &MergeOptions::default(),
        1,
    )
    .unwrap();
    assert_eq!(outcome.project.doc.chapters, vec![mark(0, "Same")]);

    let mut conflict = overlap;
    conflict[0].doc.chapters = vec![mark(0, "First")];
    conflict[1].doc.chapters = vec![mark(0, "Second")];
    let error = merge_slices(
        vec![(pdf.clone(), conflict[0].clone()), (pdf.clone(), conflict[1].clone())],
        &files[..2],
        &MergeOptions::default(),
        1,
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("chapter mark on page 0 differs between slice 1 and slice 2"),
        "{error}"
    );

    let first = merge_slices(
        vec![(pdf.clone(), conflict[0].clone()), (pdf.clone(), conflict[1].clone())],
        &files[..2],
        &MergeOptions {
            force: false,
            on_conflict: MergeConflict::First,
        },
        1,
    )
    .unwrap();
    assert_eq!(first.project.doc.chapters, vec![mark(0, "First")]);
    let last = merge_slices(
        vec![(pdf.clone(), conflict[0].clone()), (pdf, conflict[1].clone())],
        &files[..2],
        &MergeOptions {
            force: false,
            on_conflict: MergeConflict::Last,
        },
        1,
    )
    .unwrap();
    assert_eq!(last.project.doc.chapters, vec![mark(0, "Second")]);
}

#[test]
fn settings_and_ui_differences_warn_and_keep_first() {
    let (pdf, slices) = non_overlapping_slices();
    let files = files(2);
    let mut second = slices[1].clone();
    second.settings.target_width_px = 999;
    second.ui.preset = Some("7".to_owned());
    let outcome = merge_slices(
        vec![(pdf.clone(), slices[0].clone()), (pdf, second)],
        &files,
        &MergeOptions::default(),
        1,
    )
    .unwrap();
    assert_eq!(outcome.project.settings, slices[0].settings);
    assert_eq!(outcome.project.ui, slices[0].ui);
    assert!(outcome
        .warnings
        .iter()
        .any(|warning| warning == "warning: slice 2 settings differ; keeping slice 1 settings"));
    assert!(outcome
        .warnings
        .iter()
        .any(|warning| warning == "warning: slice 2 ui differ; keeping slice 1 ui"));
}

#[test]
fn preserves_translation_state_and_language() {
    let pdf = b"%PDF-1.4 synthetic".to_vec();
    let doc = document(6, vec![mark(0, "One"), mark(2, "Two"), mark(4, "Three")]);
    let mut source = project(doc);
    source.settings.language = "en".to_owned();
    source.translation = Some(TranslationInfo {
        source_language: "es".to_owned(),
        target_language: "en".to_owned(),
        source_bundle: Some("book-slice-01.S2E".to_owned()),
        status: TranslationStatus::InProgress,
        updated_at: 10,
    });
    source.doc.pages[0].text[0].translation = Some(TextTranslation {
        language: "en".to_owned(),
        added: false,
        source_block: None,
    });
    source.doc.pages[0].translation = Some(PageTranslation {
        status: PageTranslationStatus::Translated,
        updated_at: 11,
    });
    source.doc.pages[2].text[0].translation = Some(TextTranslation {
        language: "en".to_owned(),
        added: true,
        source_block: Some(1),
    });

    let slices = split_project(&pdf, &source, &options(2), 100).unwrap();
    let projects: Vec<Project> = slices.into_iter().map(|slice| slice.project).collect();
    let outcome = merge_slices(
        projects
            .iter()
            .cloned()
            .map(|project| (pdf.clone(), project))
            .collect(),
        &files(3),
        &MergeOptions::default(),
        777,
    )
    .unwrap();

    assert!(outcome.project.series.is_none());
    assert_eq!(outcome.project.settings.language, "en");
    let translation = outcome.project.translation.as_ref().unwrap();
    assert_eq!(translation.source_language, "es");
    assert_eq!(translation.target_language, "en");
    assert_eq!(translation.status, TranslationStatus::InProgress);
    assert_eq!(translation.updated_at, 777);
    assert_eq!(
        outcome.project.doc.pages[0].translation.as_ref().unwrap().status,
        PageTranslationStatus::Translated
    );
    assert!(outcome.project.doc.pages[0].text[0].translation.is_some());
    assert!(outcome.project.doc.pages[2].text[0]
        .translation
        .as_ref()
        .unwrap()
        .added);
}

#[test]
fn partial_contiguous_merge_is_a_plain_project() {
    let (pdf, slices) = non_overlapping_slices();
    let subset = vec![slices[1].clone(), slices[2].clone()];
    let subset_files = vec!["two.S2E".to_owned(), "three.S2E".to_owned()];
    let outcome = merge_slices(
        subset
            .into_iter()
            .map(|project| (pdf.clone(), project))
            .collect(),
        &subset_files,
        &MergeOptions::default(),
        1,
    )
    .unwrap();
    assert!(outcome.project.series.is_none());
    assert_eq!(
        outcome
            .project
            .doc
            .pages
            .iter()
            .map(|page| page.index)
            .collect::<Vec<_>>(),
        vec![2, 3, 4, 5]
    );
    assert_eq!(
        outcome.project.doc.chapters,
        vec![mark(2, "Two"), mark(4, "Three")]
    );
    assert_eq!(outcome.project.doc.meta, slices[1].doc.meta);
}
