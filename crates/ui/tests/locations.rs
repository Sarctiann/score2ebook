use score2ebook_core::epub::{Chapter, ChapterItem, EpubBook};
use score2ebook_core::model::{Document, Meta, Page, PageKind};
use score2ebook_ui::{meta_json, page_locations};

fn page(index: u32, kind: PageKind) -> Page {
    Page {
        index,
        size: (595.0, 842.0),
        kind,
        columns: vec![],
        text: vec![],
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
    }
}

fn doc(pages: Vec<Page>) -> Document {
    Document {
        source: String::new(),
        meta: Meta {
            title: "Book".to_owned(),
            author: None,
        },
        pages,
        chapters: vec![],
    }
}

fn book(chapters: Vec<Vec<ChapterItem>>) -> EpubBook {
    EpubBook {
        title: "Book".to_owned(),
        author: None,
        language: "es".to_owned(),
        chapters: chapters
            .into_iter()
            .map(|items| Chapter {
                title: "C".to_owned(),
                items,
            })
            .collect(),
        style: String::new(),
    }
}

#[test]
fn pages_without_items_inherit_the_previous_chapter_and_anchor() {
    let doc = doc(vec![
        page(0, PageKind::Vector),
        page(1, PageKind::Vector),
        page(2, PageKind::Vector),
    ]);
    let book = book(vec![
        vec![ChapterItem::Paragraph {
            text: "a".to_owned(),
            page: 0,
        }],
        vec![ChapterItem::Paragraph {
            text: "b".to_owned(),
            page: 2,
        }],
    ]);

    let locations = page_locations(&doc, &book);
    assert_eq!(locations[0].chapter, 1);
    assert_eq!(locations[0].anchor, "p0");
    assert!(locations[0].has_content);

    assert_eq!(locations[1].chapter, 1);
    assert_eq!(locations[1].anchor, "p0");
    assert!(!locations[1].has_content);

    assert_eq!(locations[2].chapter, 2);
    assert_eq!(locations[2].anchor, "p2");
}

#[test]
fn a_scanned_page_without_items_has_no_anchor() {
    let doc = doc(vec![page(0, PageKind::Scanned)]);
    let book = book(vec![]);
    let locations = page_locations(&doc, &book);
    assert_eq!(locations[0].kind, PageKind::Scanned);
    assert_eq!(locations[0].anchor, "");
    assert!(!locations[0].has_content);
}

#[test]
fn a_scanned_page_with_items_has_content() {
    let doc = doc(vec![page(0, PageKind::Scanned)]);
    let book = book(vec![vec![ChapterItem::Paragraph {
        text: "a".to_owned(),
        page: 0,
    }]]);
    let locations = page_locations(&doc, &book);
    assert_eq!(locations[0].kind, PageKind::Scanned);
    assert_eq!(locations[0].chapter, 1);
    assert_eq!(locations[0].anchor, "p0");
    assert!(locations[0].has_content);
}

#[test]
fn presets_carry_their_physical_size() {
    let doc = doc(vec![page(0, PageKind::Vector)]);
    let meta = meta_json(&doc, &book(vec![]));
    let presets = meta["presets"].as_array().unwrap();
    assert_eq!(presets.len(), 3);
    assert_eq!(presets[0]["width_mm"].as_f64(), Some(90.8));
    assert_eq!(presets[0]["height_mm"].as_f64(), Some(122.6));
    assert_eq!(presets[1]["width_mm"].as_f64(), Some(107.0));
    assert_eq!(presets[1]["height_mm"].as_f64(), Some(142.2));
    assert_eq!(presets[2]["width_mm"].as_f64(), Some(152.4));
    assert_eq!(presets[2]["height_mm"].as_f64(), Some(203.2));
}

#[test]
fn meta_lists_pages_and_the_three_presets() {
    let doc = doc(vec![page(0, PageKind::Vector), page(1, PageKind::Scanned)]);
    let book = book(vec![vec![ChapterItem::Paragraph {
        text: "a".to_owned(),
        page: 0,
    }]]);
    let meta = meta_json(&doc, &book);
    assert_eq!(meta["pages"].as_array().unwrap().len(), 2);
    assert_eq!(meta["pages"][0]["chapter"], 1);
    assert_eq!(meta["pages"][0]["anchor"], "p0");
    let presets: Vec<_> = meta["presets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|preset| preset["id"].as_str().unwrap())
        .collect();
    assert_eq!(presets, vec!["6", "7", "10"]);
}
