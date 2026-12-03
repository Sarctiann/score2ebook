//! Page furniture: running headers and page numbers never reach the text flow.

use std::collections::{HashMap, HashSet};

use crate::model::{BlockKind, Page};

/// Lines in the top 6% of the page are running-header candidates.
const HEADER_BAND: f32 = 0.06;
/// A repeated line must appear on at least this many pages.
const REPEAT_MIN: usize = 3;
/// Page numbers sit in the outer 6% top or bottom.
const DIGIT_BAND: f32 = 0.06;

pub fn drop_page_furniture(pages: &mut [Page]) {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for page in pages.iter() {
        for block in &page.text {
            if block.rect.y0 < page.size.1 * HEADER_BAND {
                *counts.entry(normalise(&block.text)).or_default() += 1;
            }
        }
    }

    let repeated: HashSet<String> = counts
        .into_iter()
        .filter(|(_, count)| *count >= REPEAT_MIN)
        .map(|(text, _)| text)
        .collect();

    for page in pages.iter_mut() {
        let height = page.size.1;
        for block in &mut page.text {
            // Only prose can be furniture here: a Heading is a real title and
            // a Caption or Footnote is content the reader wants.
            if block.kind != BlockKind::Prose {
                continue;
            }

            let top = block.rect.y0 < height * HEADER_BAND;
            let bottom = block.rect.y1 > height * (1.0 - DIGIT_BAND);

            let repeated_header = top && repeated.contains(&normalise(&block.text));
            let folio = is_number(&block.text) && (top || bottom);
            if repeated_header || folio {
                block.kind = BlockKind::RunningHeader;
            }
        }
    }
}

fn is_number(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && text.chars().all(|ch| ch.is_ascii_digit())
}

fn normalise(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
