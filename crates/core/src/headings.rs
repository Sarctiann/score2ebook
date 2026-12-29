//! Book-mode block classification: headings, subheadings, list items, captions,
//! footnotes and code listings.

use crate::model::{BlockKind, TextBlock};

/// Per-block style summary kept transiently between styled extraction and book
/// classification. Never serialized.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct BookBlockStyle {
    pub max_font_size: f32,
    pub bold_share: f32,
    pub monospace_share: f32,
    pub line_count: usize,
}

const CODE_MONOSPACE_SHARE: f32 = 0.6;
const HEADING_FONT_RATIO: f32 = 1.15;
const HEADING_BOLD_SHARE: f32 = 0.80;
const SUBHEADING_FONT_RATIO: f32 = 1.05;
const SUBHEADING_BOLD_SHARE: f32 = 0.50;
const HEADING_MAX_CHARS: usize = 120;
const HEADING_MAX_WORDS: usize = 12;
const HEADING_MAX_LINES: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HeadingPattern {
    /// `Chapter 3`, `Part II`, `Appendix A`, `Section 5.2`, localized labels.
    Label,
    /// `1.7.4 Files`.
    Dotted,
    /// `3 Processes`.
    TopLevelPlain,
    /// `1. Introduction`: a list marker until prominence makes it a heading.
    NumberDot,
}

/// True when a line's style says it belongs to a code listing.
pub fn is_code_style(style: &BookBlockStyle) -> bool {
    style.monospace_share >= CODE_MONOSPACE_SHARE
}

/// Classifies provisional book blocks in place using their transient styles.
pub fn classify_book_blocks(
    blocks: &mut [TextBlock],
    styles: &[BookBlockStyle],
    page_size: (f32, f32),
    body_font_size: f32,
) {
    for (index, block) in blocks.iter_mut().enumerate() {
        if block.kind == BlockKind::Code {
            continue;
        }
        let style = styles.get(index).copied().unwrap_or_default();
        classify_block(block, style, page_size, body_font_size);
    }
}

fn classify_block(
    block: &mut TextBlock,
    style: BookBlockStyle,
    page_size: (f32, f32),
    body_font_size: f32,
) {
    let raw = block.text.trim().to_owned();
    if raw.is_empty() {
        block.kind = BlockKind::Prose;
        return;
    }

    let (page_width, page_height) = page_size;
    if crate::textflow::is_caption(&raw) {
        block.text = raw;
        block.kind = BlockKind::Caption;
        return;
    }
    if block.rect.y0 > page_height * 0.88 && block.rect.x0 < page_width * 0.20 {
        block.kind = BlockKind::Footnote;
        return;
    }
    if !raw.chars().any(|ch| ch.is_alphabetic()) {
        block.text = raw;
        block.kind = BlockKind::Prose;
        return;
    }

    let line_count = style.line_count.max(1);
    let chars = raw.chars().count();
    let word_count = raw.split_whitespace().count();
    let ends_sentence = raw.trim_end().ends_with(['.', ',', ';']);
    let short_isolated = line_count <= HEADING_MAX_LINES
        && chars <= HEADING_MAX_CHARS
        && word_count <= HEADING_MAX_WORDS
        && !ends_sentence;
    let prominence = is_prominent(&style, body_font_size);
    let pattern = heading_pattern(&raw);
    let list = is_list_marker(&raw);

    if let Some(pattern) = pattern {
        if pattern == HeadingPattern::NumberDot && list {
            if short_isolated && prominence {
                set_heading(block, &raw);
            } else {
                set_list_item(block);
            }
            return;
        }
        if short_isolated {
            set_heading(block, &raw);
            return;
        }
    }

    if list {
        set_list_item(block);
        return;
    }

    if short_isolated && prominence {
        set_heading(block, &raw);
        return;
    }

    // A short mixed-case line with weaker prominence stays a subheading and
    // never becomes a navigable chapter mark.
    if short_isolated && looks_like_title(&raw) {
        let larger =
            body_font_size > 0.0 && style.max_font_size >= body_font_size * SUBHEADING_FONT_RATIO;
        if larger || style.bold_share >= SUBHEADING_BOLD_SHARE {
            block.text = raw;
            block.kind = BlockKind::Subheading;
            return;
        }
    }

    block.text = raw;
    block.kind = BlockKind::Prose;
}

fn is_prominent(style: &BookBlockStyle, body_font_size: f32) -> bool {
    let larger = body_font_size > 0.0 && style.max_font_size >= body_font_size * HEADING_FONT_RATIO;
    larger || style.bold_share >= HEADING_BOLD_SHARE
}

fn set_heading(block: &mut TextBlock, raw: &str) {
    let text = if is_all_caps(raw) {
        crate::textflow::canonical_heading(raw).unwrap_or_else(|| raw.to_owned())
    } else {
        raw.to_owned()
    };
    block.text = text;
    block.kind = BlockKind::Heading;
}

fn set_list_item(block: &mut TextBlock) {
    let trimmed = block.text.trim();
    if let Some(stripped) = crate::textflow::strip_list_marker(trimmed) {
        block.text = stripped;
    }
    block.kind = BlockKind::ListItem;
}

pub(crate) fn is_list_marker(text: &str) -> bool {
    crate::textflow::strip_list_marker(text).is_some()
}

pub(crate) fn heading_pattern(text: &str) -> Option<HeadingPattern> {
    let trimmed = text.trim_start();
    let mut words = trimmed.split_whitespace();
    let first = words.next()?;

    let folded = fold_case(first.trim_end_matches(':'));
    if is_chapter_label(&folded) {
        if let Some(number) = words.next() {
            if is_heading_number(number) {
                return Some(HeadingPattern::Label);
            }
        }
    }

    let bytes = trimmed.as_bytes();
    let mut index = 0;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    if index == 0 {
        return None;
    }
    let digits_end = index;
    let mut dots = 0usize;
    while index + 1 < bytes.len() && bytes[index] == b'.' && bytes[index + 1].is_ascii_digit() {
        dots += 1;
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
    }
    let tail = &trimmed[index..];
    if dots > 0 {
        if tail.starts_with(char::is_whitespace) {
            let rest = tail.trim_start();
            if rest.chars().any(|ch| ch.is_alphabetic()) {
                return Some(HeadingPattern::Dotted);
            }
        }
        return None;
    }

    if index == digits_end {
        if tail.starts_with(". ") || tail.starts_with(") ") {
            let rest = tail[2..].trim_start();
            if rest.chars().any(|ch| ch.is_alphabetic()) {
                return Some(HeadingPattern::NumberDot);
            }
            return None;
        }
        if tail.starts_with(char::is_whitespace) {
            let rest = tail.trim_start();
            let starts_upper = rest.chars().next().is_some_and(|ch| ch.is_uppercase());
            if starts_upper && rest.chars().any(|ch| ch.is_alphabetic()) {
                return Some(HeadingPattern::TopLevelPlain);
            }
        }
    }
    None
}

fn is_chapter_label(folded: &str) -> bool {
    matches!(
        folded,
        "chapter" | "part" | "appendix" | "section" | "capitulo" | "parte" | "apendice" | "seccion"
    )
}

fn is_heading_number(token: &str) -> bool {
    let token = token.trim_matches([':', '.']);
    if token.is_empty() {
        return false;
    }
    if token.chars().all(|ch| ch.is_ascii_digit() || ch == '.') {
        return token.chars().any(|ch| ch.is_ascii_digit());
    }
    if token.chars().all(|ch| ch.is_ascii_uppercase()) {
        // Roman numerals (`II`, `IV`) and letter appendices (`A`).
        return token.chars().all(|ch| "IVXLCDM".contains(ch)) || token.chars().count() == 1;
    }
    false
}

fn fold_case(text: &str) -> String {
    text.to_lowercase()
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

fn looks_like_title(text: &str) -> bool {
    let trimmed = text.trim();
    let first_letter = trimmed.chars().find(|ch| ch.is_alphabetic());
    first_letter.is_some_and(|ch| ch.is_uppercase()) && trimmed.chars().any(|ch| ch.is_lowercase())
}

fn is_all_caps(text: &str) -> bool {
    let letters: Vec<char> = text.chars().filter(|ch| ch.is_alphabetic()).collect();
    letters.len() >= 3 && letters.iter().all(|ch| ch.is_uppercase())
}
