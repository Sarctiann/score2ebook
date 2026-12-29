//! Page furniture: running headers and page numbers never reach the text flow.

use std::collections::{HashMap, HashSet};

use crate::model::{BlockKind, Page};

/// Lines in the top 8% of the page are running-header candidates. Scans place
/// the header a little lower than typeset pages.
const HEADER_BAND: f32 = 0.08;
/// A repeated line must appear on at least this many pages.
const REPEAT_MIN: usize = 3;
/// Page numbers sit in the outer 6% top or bottom.
const DIGIT_BAND: f32 = 0.06;

pub fn drop_page_furniture(pages: &mut [Page]) {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut first_heading: HashMap<String, u32> = HashMap::new();
    for page in pages.iter() {
        for block in &page.text {
            if block.rect.y0 < page.size.1 * HEADER_BAND {
                *counts.entry(normalise(&block.text)).or_default() += 1;
                if block.kind == BlockKind::Heading {
                    first_heading
                        .entry(heading_key(&block.text))
                        .or_insert(page.index);
                }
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
            let normalised = normalise(&block.text);
            let top = block.rect.y0 < height * HEADER_BAND;
            let bottom = block.rect.y1 > height * (1.0 - DIGIT_BAND);

            if block.kind == BlockKind::Heading {
                let repeated_heading = top
                    && first_heading
                        .get(&heading_key(&block.text))
                        .is_some_and(|first| page.index > *first);
                if repeated_heading {
                    block.kind = BlockKind::RunningHeader;
                }
                continue;
            }

            let folio = is_number(&block.text) && (top || bottom);
            // Textual footnotes are content. An isolated number in the furniture
            // band is a folio even when text classification called it a footnote.
            if block.kind != BlockKind::Prose && !(block.kind == BlockKind::Footnote && folio) {
                continue;
            }

            let repeated_header =
                block.kind == BlockKind::Prose && top && repeated.contains(&normalised);
            if repeated_header || folio {
                block.kind = BlockKind::RunningHeader;
            }
        }
    }
}

/// Book mode: running headers often sit below the 8% music band and carry the
/// page folio, so the line changes on every page. Demote the top line of a page
/// when it contains the page folio or when its digit-stripped text repeats on at
/// least three pages. Music mode keeps its existing furniture pass unchanged.
pub fn drop_book_running_headers(pages: &mut [Page]) {
    const BOOK_HEADER_BAND: f32 = 0.16;
    const REPEAT_MIN: usize = 3;

    let mut counts: HashMap<String, usize> = HashMap::new();
    for page in pages.iter() {
        let limit = page.size.1 * BOOK_HEADER_BAND;
        let Some(top) = top_line_y(page) else {
            continue;
        };
        if top >= limit {
            continue;
        }
        for block in &page.text {
            if (block.rect.y0 - top).abs() > 1.0 || block.rect.y0 >= limit {
                continue;
            }
            if matches!(block.kind, BlockKind::Caption | BlockKind::Footnote) {
                continue;
            }
            *counts.entry(book_header_key(&block.text)).or_default() += 1;
        }
    }
    let repeated: HashSet<String> = counts
        .into_iter()
        .filter(|(_, count)| *count >= REPEAT_MIN)
        .map(|(text, _)| text)
        .collect();

    for page in pages.iter_mut() {
        let limit = page.size.1 * BOOK_HEADER_BAND;
        let Some(top) = top_line_y(page) else {
            continue;
        };
        if top >= limit {
            continue;
        }
        for block in &mut page.text {
            if (block.rect.y0 - top).abs() > 1.0 || block.rect.y0 >= limit {
                continue;
            }
            if !matches!(
                block.kind,
                BlockKind::Heading | BlockKind::Subheading | BlockKind::Prose
            ) {
                continue;
            }
            if has_page_folio(&block.text, page.index)
                || repeated.contains(&book_header_key(&block.text))
            {
                block.kind = BlockKind::RunningHeader;
            }
        }
    }
}

fn top_line_y(page: &Page) -> Option<f32> {
    page.text
        .iter()
        .map(|block| block.rect.y0)
        .filter(|y| y.is_finite())
        .min_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
}

fn has_page_folio(text: &str, page_index: u32) -> bool {
    let current = page_index as u64;
    let next = current + 1;
    text.split_whitespace().any(|token| {
        let trimmed = token.trim_matches(|ch: char| !ch.is_ascii_alphanumeric());
        if trimmed.is_empty() || !trimmed.chars().all(|ch| ch.is_ascii_digit()) {
            return false;
        }
        trimmed
            .parse::<u64>()
            .is_ok_and(|number| number == current || number == next)
    })
}

fn book_header_key(text: &str) -> String {
    let mut key = String::new();
    let mut in_digits = false;
    for ch in normalise(text).chars() {
        if ch.is_ascii_digit() {
            if !in_digits {
                key.push('#');
                in_digits = true;
            }
        } else {
            in_digits = false;
            if !ch.is_whitespace() {
                key.push(ch);
            }
        }
    }
    key
}

fn is_number(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && text.chars().all(|ch| ch.is_ascii_digit())
}

/// A running header repeats the chapter label but drops its subtitle:
/// `CAPÍTULO NUEVE` is the same running header as `CAPÍTULO NUEVE Teoría…`.
fn heading_key(text: &str) -> String {
    let mut words = text.split_whitespace();
    let Some(first) = words.next() else {
        return normalise(text);
    };
    let first = normalise(first);
    let Some(second) = words.next() else {
        return normalise(text);
    };
    let second = normalise(second);

    if first == "capitulo" {
        format!("{first} {second}")
    } else if first == "parte" && is_roman(&second) {
        format!("{first} {second}")
    } else {
        normalise(text)
    }
}

fn is_roman(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|ch| matches!(ch, 'i' | 'v' | 'x' | 'l' | 'c' | 'd' | 'm'))
}

fn normalise(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
        .chars()
        .map(|ch| match ch {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            other => other,
        })
        .collect()
}
