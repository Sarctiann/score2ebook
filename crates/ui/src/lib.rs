//! Local, read-only preview of a converted book.

use std::collections::HashMap;

use score2ebook_core::epub::EpubBook;
use score2ebook_core::model::{Document, PageKind};
use serde_json::json;

/// Where one PDF page lands in the generated EPUB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageLocation {
    pub page: u32,
    pub kind: PageKind,
    /// 1-based chapter file, matching `OEBPS/text/chN.xhtml`.
    pub chapter: usize,
    /// Anchor id inside that chapter; empty when no page has content yet.
    pub anchor: String,
    pub has_content: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub width: u32,
    pub height: u32,
}

/// CSS-pixel viewports for the target readers, portrait.
pub const PRESETS: &[Preset] = &[
    Preset {
        id: "6",
        label: "6\"",
        width: 536,
        height: 724,
    },
    Preset {
        id: "7",
        label: "7\"",
        width: 632,
        height: 840,
    },
    Preset {
        id: "10",
        label: "10\"",
        width: 702,
        height: 936,
    },
];

pub fn page_locations(doc: &Document, book: &EpubBook) -> Vec<PageLocation> {
    let mut page_chapter: HashMap<u32, usize> = HashMap::new();
    for (index, chapter) in book.chapters.iter().enumerate() {
        for item in &chapter.items {
            page_chapter.entry(item.page()).or_insert(index + 1);
        }
    }

    let mut last_chapter = 0usize;
    let mut last_anchor = String::new();

    doc.pages
        .iter()
        .map(|page| {
            let (chapter, anchor, has_content) = if page.kind == PageKind::Scanned {
                (last_chapter, last_anchor.clone(), false)
            } else if let Some(&chapter) = page_chapter.get(&page.index) {
                last_chapter = chapter;
                last_anchor = format!("p{}", page.index);
                (chapter, last_anchor.clone(), true)
            } else {
                (last_chapter, last_anchor.clone(), false)
            };

            PageLocation {
                page: page.index,
                kind: page.kind,
                chapter,
                anchor,
                has_content,
            }
        })
        .collect()
}

pub fn meta_json(doc: &Document, book: &EpubBook) -> serde_json::Value {
    let pages: Vec<_> = page_locations(doc, book)
        .into_iter()
        .map(|location| {
            json!({
                "page": location.page,
                "kind": match location.kind {
                    PageKind::Vector => "vector",
                    PageKind::Scanned => "scanned",
                },
                "chapter": location.chapter,
                "anchor": location.anchor,
                "has_content": location.has_content,
            })
        })
        .collect();

    let presets: Vec<_> = PRESETS
        .iter()
        .map(|preset| {
            json!({
                "id": preset.id,
                "label": preset.label,
                "width": preset.width,
                "height": preset.height,
            })
        })
        .collect();

    json!({ "pages": pages, "presets": presets })
}
