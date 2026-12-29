//! Chapter marks: where the EPUB splits and what each nav entry says.

use std::collections::{HashMap, HashSet};

use crate::model::{BlockKind, ChapterMark, Document, Page};

/// A front-matter page is before the first `PARTE`/`CAPÍTULO` heading. A scan
/// may lose that label; its title is then a large `Subheading` in the top band.
const TOP_TITLE_BAND: f32 = 0.06;
const TOP_TITLE_MIN_FRACTION: f32 = 0.022;

/// One mark per page that carries a heading, in page order. Several headings on
/// one page (a part and a chapter, say) join into one title.
pub fn marks(pages: &[Page]) -> Vec<ChapterMark> {
    let start = front_matter_end(pages).unwrap_or(0);
    let mut marks = collect(&pages[start..], |_| false);
    merge_bare_labels(&mut marks);
    marks
}

/// Marks for book mode: one mark per page carrying real `Heading` blocks,
/// joined into one title. No `Subheading` fallback and no outline-only marks;
/// running headers have already been demoted by the furniture pass.
pub fn book_marks(pages: &[Page]) -> Vec<ChapterMark> {
    pages
        .iter()
        .filter_map(|page| {
            let titles: Vec<&str> = page
                .text
                .iter()
                .filter(|block| block.kind == BlockKind::Heading)
                .map(|block| clean_title(block.text.trim()))
                .filter(|title| !title.is_empty())
                .collect();
            if titles.is_empty() {
                None
            } else {
                Some(ChapterMark {
                    page: page.index,
                    title: titles.join(" — "),
                })
            }
        })
        .collect()
}

/// Keeps a book chapter mark in step when the heading blocks on its page are
/// edited or translated. Only a mark whose title equals the old heading join
/// changes, so outline and music marks stay untouched.
pub fn sync_heading_marks(
    doc: &mut Document,
    page: u32,
    old_headings: &[String],
    new_headings: &[String],
) {
    let old_title = joined_heading_title(old_headings);
    let new_title = joined_heading_title(new_headings);
    if old_title.is_empty() || new_title.is_empty() {
        return;
    }
    for mark in &mut doc.chapters {
        if mark.page == page && mark.title == old_title {
            mark.title = new_title.clone();
        }
    }
}

fn joined_heading_title(texts: &[String]) -> String {
    texts
        .iter()
        .map(|text| clean_title(text.trim()))
        .filter(|title| !title.is_empty())
        .collect::<Vec<_>>()
        .join(" — ")
}

/// Book-mode outline confirmation: an outline entry may promote a matching
/// short isolated block on its target page to `Heading`, but never creates a
/// mark for a page without such a block.
pub fn promote_outline_headings(pages: &mut [Page], outline: &[(u32, String)]) {
    for (page_index, title) in outline {
        let key = outline_key(title);
        if key.is_empty() {
            continue;
        }
        let Some(page) = pages.iter_mut().find(|page| page.index == *page_index) else {
            continue;
        };
        let candidate = page
            .text
            .iter()
            .enumerate()
            .filter(|(_, block)| is_outline_promotable(block))
            .filter(|(_, block)| outline_matches_block(block, title))
            .min_by_key(|(_, block)| {
                let exact = usize::from(normalise(&block.text) != key);
                (exact, block.text.split_whitespace().count(), block.id)
            })
            .map(|(index, _)| index);
        if let Some(index) = candidate {
            page.text[index].kind = BlockKind::Heading;
        }
    }
}

/// True when a block's text contains the outline entry's short key.
pub fn outline_matches_block(block: &crate::model::TextBlock, title: &str) -> bool {
    let key = outline_key(title);
    !key.is_empty() && normalise(&block.text).contains(&key)
}

fn is_outline_promotable(block: &crate::model::TextBlock) -> bool {
    const MAX_CHARS: usize = 120;
    const MAX_WORDS: usize = 12;

    match block.kind {
        BlockKind::Prose | BlockKind::Subheading => {}
        _ => return false,
    }
    let text = block.text.trim();
    if text.is_empty()
        || text.chars().count() > MAX_CHARS
        || text.split_whitespace().count() > MAX_WORDS
    {
        return false;
    }
    !text.ends_with(['.', ',', ';'])
}

/// A scan may lose the chapter number on the opener: page N says `CAPÍTULO`
/// and page N+1 says `CAPÍTULO VEINTIUNO`. Use the next page's label for the
/// opener and drop the duplicate.
fn merge_bare_labels(marks: &mut Vec<ChapterMark>) {
    let mut index = 0;
    while index + 1 < marks.len() {
        let current_page = marks[index].page;
        let next_page = marks[index + 1].page;
        if next_page != current_page + 1 {
            index += 1;
            continue;
        }

        let label = marks[index]
            .title
            .split_once(" — ")
            .map_or(marks[index].title.as_str(), |(label, _)| label);
        let lower = label.trim().to_lowercase();
        let bare = lower == "capítulo" || lower == "capitulo";
        let next_label = marks[index + 1].title.as_str();
        let next_words: Vec<&str> = next_label.split_whitespace().collect();
        let first = next_words.first().map(|word| word.to_lowercase());
        let numbered = next_words.len() == 2
            && first
                .as_deref()
                .is_some_and(|first| first == "capítulo" || first == "capitulo")
            && next_words[1].chars().all(|ch| ch.is_alphabetic());

        if !bare || !numbered {
            index += 1;
            continue;
        }

        let rest = marks[index]
            .title
            .split_once(" — ")
            .map(|(_, rest)| rest.to_owned());
        marks[index].title = match rest {
            Some(rest) => format!("{next_label} — {rest}"),
            None => next_label.to_owned(),
        };
        marks.remove(index + 1);
    }
}

/// Pages before the first `PARTE`/`CAPÍTULO` heading are front matter: their
/// headings belong to the book's own furniture, not to the reading nav.
pub fn front_matter_end(pages: &[Page]) -> Option<usize> {
    pages.iter().position(|page| {
        page.text
            .iter()
            .any(|block| block.kind == BlockKind::Heading && is_part_or_chapter(&block.text))
    })
}

fn is_part_or_chapter(text: &str) -> bool {
    let lower = text.trim_start().to_lowercase();
    lower.starts_with("parte")
        || lower.starts_with("capítulo")
        || lower.starts_with("capitulo")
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
            let entries: Vec<(&crate::model::TextBlock, &str)> = page
                .text
                .iter()
                .filter(|block| block.kind == BlockKind::Heading)
                .filter(|block| !ignored(&normalise(&block.text)))
                .map(|block| (block, clean_title(block.text.trim())))
                .filter(|(_, title)| !title.is_empty())
                .collect();
            let mut entries = entries;

            if entries.is_empty() {
                let top = page
                    .text
                    .iter()
                    .filter(|block| block.kind == BlockKind::Subheading)
                    .filter(|block| block.rect.y0 < page.size.1 * TOP_TITLE_BAND)
                    .filter(|block| {
                        block.rect.height() >= page.size.1 * TOP_TITLE_MIN_FRACTION
                    })
                    .filter(|block| !ignored(&normalise(&block.text)))
                    .min_by(|a, b| {
                        a.rect
                            .y0
                            .partial_cmp(&b.rect.y0)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    });
                if let Some(top) = top {
                    let title = clean_title(top.text.trim());
                    if !title.is_empty() {
                        entries.push((top, title));
                    }
                }
            }

            if entries.is_empty() {
                return None;
            }

            let titles: Vec<&str> = entries.iter().map(|(_, title)| *title).collect();
            let mut title = titles.join(" — ");
            if entries.len() == 1 && entries[0].0.kind == BlockKind::Subheading {
                let top = entries[0].0;
                let mut extra: Vec<&crate::model::TextBlock> = page
                    .text
                    .iter()
                    .filter(|block| block.id != top.id)
                    .filter(|block| {
                        block.rect.y0 < top.rect.y1
                            && block.rect.y1 > top.rect.y0
                            && block.rect.x0 >= top.rect.x1 - 1.0
                    })
                    .collect();
                extra.sort_by(|a, b| {
                    a.rect
                        .x0
                        .partial_cmp(&b.rect.x0)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                for block in extra {
                    title.push(' ');
                    title.push_str(block.text.trim());
                }
            }
            if let Some((heading, _)) = entries.last() {
                if let Some(subtitle) = subtitle_below(page, heading) {
                    if !normalise(&title).contains(&normalise(subtitle)) {
                        title.push_str(" — ");
                        title.push_str(subtitle);
                    }
                }
            }
            let title = title.replace(']', "I");

            Some(ChapterMark {
                page: page.index,
                title,
            })
        })
        .collect()
}

/// A chapter subtitle is typeset tight under the label. Take the first
/// subheading, or a prose block at least as tall as the label (a sparse page
/// has no body height baseline), before any body paragraph.
fn subtitle_below<'a>(page: &'a Page, heading: &crate::model::TextBlock) -> Option<&'a str> {
    const SUBTITLE_GAP_PT: f32 = 15.0;

    let label = heading.text.trim_start().to_lowercase();
    if !(label.starts_with("capítulo") || label.starts_with("capitulo")) {
        return None;
    }

    page.text
        .iter()
        .filter(|block| block.rect.y0 >= heading.rect.y1)
        .filter(|block| block.rect.y0 - heading.rect.y1 <= SUBTITLE_GAP_PT)
        .filter(|block| {
            block.kind == BlockKind::Subheading
                || (block.kind == BlockKind::Prose
                    && block.rect.height() >= heading.rect.height())
        })
        .min_by(|a, b| {
            a.rect
                .y0
                .partial_cmp(&b.rect.y0)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|block| block.text.trim())
        .filter(|text| !text.is_empty())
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

/// An outline entry is trusted only when its target page carries the heading.
/// Exported outlines often include page labels ("Jazz Theory Book - 11-2")
/// that are not headings; using them would cut a chapter in half. A page with
/// no text at all (a scan or a plate) keeps its entry.
pub fn outline_entry_matches(page: &Page, title: &str) -> bool {
    if page.text.is_empty() {
        return true;
    }
    let key = outline_key(title);
    if key.is_empty() {
        return true;
    }
    page.text
        .iter()
        .any(|block| normalise(&block.text).contains(&key))
}

/// The heading part of an outline title: up to an em dash or a spaced dash,
/// and at most three words, so a subtitle split across blocks still matches.
fn outline_key(title: &str) -> String {
    let head = title.split('—').next().unwrap_or(title);
    let head = head.split(" - ").next().unwrap_or(head);
    let words: Vec<&str> = head.split_whitespace().take(3).collect();
    normalise(&words.join(" "))
}
