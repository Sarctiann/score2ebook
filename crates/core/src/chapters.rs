//! Chapter marks: where the EPUB splits and what each nav entry says.

use std::collections::{HashMap, HashSet};

use crate::model::{BlockKind, ChapterMark, Document, Page};

/// One mark per page that carries a heading, in page order. Several headings on
/// one page (a part and a chapter, say) join into one title.
pub fn marks(pages: &[Page]) -> Vec<ChapterMark> {
    collect(pages, |_| false)
}

/// Marks for projects saved before marks were persisted. The old rule treated
/// any heading repeated on three or more pages as a running header.
pub fn legacy_marks(doc: &Document) -> Vec<ChapterMark> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for page in &doc.pages {
        for block in &page.text {
            if block.kind == BlockKind::Heading {
                *counts.entry(normalise(&block.text)).or_default() += 1;
            }
        }
    }

    let repeated: HashSet<String> = counts
        .into_iter()
        .filter(|(_, count)| *count >= 3)
        .map(|(text, _)| text)
        .collect();

    collect(&doc.pages, |text| repeated.contains(text))
}

fn collect(pages: &[Page], ignored: impl Fn(&str) -> bool) -> Vec<ChapterMark> {
    pages
        .iter()
        .filter_map(|page| {
            let titles: Vec<String> = page
                .text
                .iter()
                .filter(|block| block.kind == BlockKind::Heading)
                .filter(|block| !ignored(&normalise(&block.text)))
                .map(|block| block.text.trim())
                .map(clean_title)
                .filter(|title| !title.is_empty())
                .map(str::to_owned)
                .collect();

            (!titles.is_empty()).then(|| ChapterMark {
                page: page.index,
                title: titles.join(" — "),
            })
        })
        .collect()
}

/// Drops a decorative ampersand that sits before some part titles. It belongs
/// to the page furniture, not to the title the reader navigates by.
fn clean_title(title: &str) -> &str {
    match title.strip_prefix('&') {
        Some(rest) => rest.trim_start(),
        None => title,
    }
}

fn normalise(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
