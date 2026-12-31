//! Book-mode block construction and document-level body text metrics.

use anyhow::Result;

use crate::headings::{self, BookBlockStyle};
use crate::model::{BlockKind, Rect, TextBlock};
use crate::pdf::{PdfDoc, Word};
use crate::selection::PageSelection;
use crate::textflow::{
    is_letter_spaced, line_text, median_word_height, same_line, strip_list_marker,
};

/// Pages sampled to estimate the body font size.
const BODY_SAMPLE_PAGES: usize = 12;
/// A "long line" for body-size sampling: prose, not a heading or code line.
const LONG_LINE_MIN_WORDS: usize = 6;
const LONG_LINE_MIN_CHARS: usize = 32;
/// Same title band fraction the music classifier uses.
const HEADING_MIN_FRACTION: f32 = 0.022;
/// A line this much shorter than a title that started the block is body text.
const TITLE_SPLIT_RATIO: f32 = 0.85;
const CODE_MONOSPACE_SHARE: f32 = 0.6;
const DEFAULT_BODY_FONT_SIZE: f32 = 10.0;

/// Provisional book blocks paired with the transient style summaries the
/// classifier consumes.
pub struct BookBlocks {
    pub blocks: Vec<TextBlock>,
    pub styles: Vec<BookBlockStyle>,
}

struct BookLine {
    rect: Rect,
    words: Vec<Word>,
    text: String,
    height: f32,
    chars: usize,
    bold_chars: usize,
    mono_chars: usize,
    max_font_size: f32,
    drop_cap_indent: f32,
}

impl BookLine {
    fn mono_share(&self) -> f32 {
        share(self.mono_chars, self.chars)
    }

    fn is_code_like(&self) -> bool {
        if self.mono_share() >= CODE_MONOSPACE_SHARE {
            return true;
        }
        // A numbered code line carries a small non-monospace line-number token
        // next to the listing text; ignore it when judging the line style.
        if self.mono_chars == 0 {
            return false;
        }
        let mut saw_code = false;
        for word in &self.words {
            if is_line_number_word(word) {
                continue;
            }
            saw_code = true;
            if !word.style.monospace {
                return false;
            }
        }
        saw_code
    }
}

struct ProseBuilder {
    rect: Rect,
    text: String,
    chars: usize,
    bold_chars: usize,
    mono_chars: usize,
    max_font_size: f32,
    line_count: usize,
    min_line_height: f32,
    title_height: f32,
    is_list: bool,
    drop_cap_indent: f32,
}

impl ProseBuilder {
    fn new(line: &BookLine, min_heading_height: f32) -> Self {
        Self {
            rect: line.rect,
            text: line.text.clone(),
            chars: line.chars,
            bold_chars: line.bold_chars,
            mono_chars: line.mono_chars,
            max_font_size: line.max_font_size,
            line_count: 1,
            min_line_height: line.height,
            title_height: if line.height >= min_heading_height {
                line.height
            } else {
                0.0
            },
            is_list: strip_list_marker(&line.text).is_some(),
            drop_cap_indent: line.drop_cap_indent,
        }
    }

    fn accepts(&self, line: &BookLine, min_heading_height: f32) -> bool {
        if strip_list_marker(&line.text).is_some() {
            return false;
        }
        let gap = line.rect.y0 - self.rect.y1;
        let hanging_gap = self.drop_cap_indent > 0.0
            && line.rect.y0 > self.rect.y0 + self.min_line_height * 0.5
            && line.rect.y0 <= self.rect.y1 + line.height * 0.75;
        let gap_ok = (0.0..=line.height * 0.75).contains(&gap) || hanging_gap;
        let tall = line.height >= min_heading_height && self.min_line_height >= min_heading_height;
        let tolerance = if tall {
            line.height * 3.0
        } else {
            line.height * 1.5
        };
        let hanging = self.drop_cap_indent > 0.0
            && line.rect.x0 >= self.rect.x0 - 0.5
            && line.rect.x0 <= self.rect.x0 + self.drop_cap_indent + tolerance;
        let indent = (line.rect.x0 - self.rect.x0).abs() <= tolerance || hanging;
        let continuation = self.is_list && line.rect.x0 > self.rect.x0 + line.height * 0.5;
        let title_split =
            self.title_height > 0.0 && line.height < self.title_height * TITLE_SPLIT_RATIO;
        gap_ok && !title_split && if self.is_list { continuation } else { indent }
    }

    fn push(&mut self, line: &BookLine) {
        self.rect = self.rect.union(&line.rect);
        self.text.push(' ');
        self.text.push_str(&line.text);
        self.chars += line.chars;
        self.bold_chars += line.bold_chars;
        self.mono_chars += line.mono_chars;
        self.max_font_size = self.max_font_size.max(line.max_font_size);
        self.line_count += 1;
        self.min_line_height = self.min_line_height.min(line.height);
        self.drop_cap_indent = self.drop_cap_indent.max(line.drop_cap_indent);
    }

    fn finish(self) -> (TextBlock, BookBlockStyle) {
        let style = BookBlockStyle {
            max_font_size: self.max_font_size,
            bold_share: share(self.bold_chars, self.chars),
            monospace_share: share(self.mono_chars, self.chars),
            line_count: self.line_count,
        };
        (
            TextBlock {
                id: 0,
                rect: self.rect,
                text: self.text.trim().to_owned(),
                kind: BlockKind::Prose,
                translation: None,
            },
            style,
        )
    }
}

/// Deterministic body font size from a sample of selected pages: weighted
/// median of word font sizes on long prose lines, with a geometry fallback for
/// scans or pages without style data.
pub fn body_font_size(pdf: &PdfDoc, selection: Option<&PageSelection>) -> Result<f32> {
    if let Some(selection) = selection {
        selection.validate(pdf.page_count()? as u32)?;
    }
    let selected: Vec<usize> = (0..pdf.page_count()?)
        .filter(|index| selection.is_none_or(|selection| selection.contains(*index as u32)))
        .collect();
    if selected.is_empty() {
        return Ok(DEFAULT_BODY_FONT_SIZE);
    }
    let sample: Vec<usize> = if selected.len() <= BODY_SAMPLE_PAGES {
        selected
    } else {
        (0..BODY_SAMPLE_PAGES)
            .map(|step| {
                let offset = step * (selected.len() - 1) / (BODY_SAMPLE_PAGES - 1);
                selected[offset]
            })
            .collect()
    };

    let mut long_samples: Vec<(f32, usize)> = Vec::new();
    let mut all_samples: Vec<(f32, usize)> = Vec::new();
    let mut heights: Vec<f32> = Vec::new();
    for index in sample {
        let words = pdf.page(index)?.words()?;
        for line_words in group_lines(words) {
            let chars: usize = line_words
                .iter()
                .map(|word| word.text.chars().count())
                .sum();
            let long = line_words.len() >= LONG_LINE_MIN_WORDS || chars >= LONG_LINE_MIN_CHARS;
            for word in &line_words {
                let weight = word.text.chars().count().max(1);
                let size = word_font_size(word);
                heights.push(word.rect.height());
                if size <= 0.0 {
                    continue;
                }
                all_samples.push((size, weight));
                if long {
                    long_samples.push((size, weight));
                }
            }
        }
    }

    let samples = if long_samples.is_empty() {
        all_samples
    } else {
        long_samples
    };
    if !samples.is_empty() {
        return Ok(weighted_median(samples));
    }
    heights.retain(|height| *height > 0.0);
    if heights.is_empty() {
        return Ok(DEFAULT_BODY_FONT_SIZE);
    }
    heights.sort_by(f32::total_cmp);
    Ok(heights[heights.len() / 2])
}

/// Median styled font size of a word set; used for per-page fallbacks such as
/// OCR words whose style comes from geometry.
pub fn median_font_size(words: &[Word]) -> f32 {
    let mut sizes: Vec<f32> = words
        .iter()
        .map(word_font_size)
        .filter(|size| *size > 0.0)
        .collect();
    if sizes.is_empty() {
        return DEFAULT_BODY_FONT_SIZE;
    }
    sizes.sort_by(f32::total_cmp);
    sizes[sizes.len() / 2]
}

/// Builds provisional book blocks from styled words, detecting multi-line
/// monospace runs as `Code` before grouping prose lines. The returned styles
/// line up one-to-one with the blocks.
pub fn build_book_blocks(
    words: Vec<Word>,
    page_size: (f32, f32),
    body_font_size: f32,
) -> BookBlocks {
    let min_heading_height = page_size.1 * HEADING_MIN_FRACTION;
    let mut lines: Vec<BookLine> = Vec::new();
    for mut line_words in group_lines(words) {
        let rect = line_words
            .iter()
            .map(|word| word.rect)
            .reduce(|a, b| a.union(&b))
            .expect("a grouped line is non-empty");
        let height = if is_letter_spaced(&line_words) {
            rect.height()
        } else {
            median_word_height(&line_words)
        };
        let large = height >= min_heading_height
            || (body_font_size > 0.0 && height >= body_font_size * 1.15);
        let text = line_text(&line_words, large);
        if text.trim().is_empty() {
            continue;
        }
        let (chars, bold_chars, mono_chars, max_font_size) =
            line_stats(&line_words, body_font_size);
        let drop_cap_indent = line_words
            .iter()
            .filter(|word| is_drop_cap_token(word, body_font_size))
            .map(|word| word.rect.x1 - rect.x0)
            .fold(0.0_f32, f32::max);
        lines.push(BookLine {
            rect,
            words: std::mem::take(&mut line_words),
            text,
            height,
            chars,
            bold_chars,
            mono_chars,
            max_font_size,
            drop_cap_indent,
        });
    }

    let lines = merge_code_line_numbers(lines);

    let mut blocks: Vec<TextBlock> = Vec::new();
    let mut styles: Vec<BookBlockStyle> = Vec::new();
    let mut current: Option<ProseBuilder> = None;
    let mut index = 0usize;
    while index < lines.len() {
        if lines[index].is_code_like() {
            let mut end = index + 1;
            let mut code_lines = 1usize;
            while end < lines.len() && lines_adjacent(&lines[end - 1], &lines[end]) {
                if lines[end].is_code_like() {
                    code_lines += 1;
                    end += 1;
                } else if is_line_number_line(&lines[end]) {
                    end += 1;
                } else {
                    break;
                }
            }
            if code_lines >= 2 {
                finish_prose(&mut current, &mut blocks, &mut styles);
                let (block, style) = code_block(&lines[index..end]);
                blocks.push(block);
                styles.push(style);
                index = end;
                continue;
            }
        }

        let line = &lines[index];
        index += 1;
        if !line.text.chars().any(|ch| ch.is_alphanumeric()) {
            continue;
        }
        let continues = current
            .as_ref()
            .is_some_and(|builder| builder.accepts(line, min_heading_height));
        if continues {
            current.as_mut().expect("checked above").push(line);
        } else {
            finish_prose(&mut current, &mut blocks, &mut styles);
            current = Some(ProseBuilder::new(line, min_heading_height));
        }
    }
    finish_prose(&mut current, &mut blocks, &mut styles);

    for (index, block) in blocks.iter_mut().enumerate() {
        block.id = index as u32 + 1;
    }
    BookBlocks { blocks, styles }
}

fn is_line_number_word(word: &Word) -> bool {
    !word.style.monospace
        && !word.text.is_empty()
        && word.text.chars().count() <= 4
        && word.text.chars().all(|ch| ch.is_ascii_digit())
}

fn is_line_number_line(line: &BookLine) -> bool {
    line.words.iter().all(is_line_number_word) && !line.words.is_empty()
}

/// Merges a standalone line-number token with the monospace code line on the
/// same visual row, so numbered listings keep their numbers inside `Code`.
fn merge_code_line_numbers(lines: Vec<BookLine>) -> Vec<BookLine> {
    let mut merged: Vec<BookLine> = Vec::new();
    for line in lines {
        let last = merged.last_mut();
        let pairs = last.is_some_and(|previous| {
            let previous_row = previous.rect.y0 < previous.rect.y1;
            let row_overlap = {
                let overlap =
                    (previous.rect.y1.min(line.rect.y1) - previous.rect.y0.max(line.rect.y0))
                        .max(0.0);
                let shortest = previous
                    .rect
                    .height()
                    .min(line.rect.height())
                    .max(f32::EPSILON);
                previous_row && overlap / shortest >= 0.5
            };
            row_overlap
                && ((is_line_number_line(previous) && line.is_code_like() && !is_line_number_line(&line))
                    || (previous.is_code_like()
                        && !is_line_number_line(previous)
                        && is_line_number_line(&line)))
        });
        if pairs {
            let previous = merged.last_mut().expect("checked above");
            previous.rect = previous.rect.union(&line.rect);
            previous.words.extend(line.words);
            previous
                .words
                .sort_by(|a, b| a.rect.x0.total_cmp(&b.rect.x0));
            previous.chars += line.chars;
            previous.bold_chars += line.bold_chars;
            previous.mono_chars += line.mono_chars;
            previous.max_font_size = previous.max_font_size.max(line.max_font_size);
            previous.height = previous.height.min(line.height);
            previous.text = line_text(&previous.words, false);
            continue;
        }
        merged.push(line);
    }
    merged
}

fn finish_prose(
    current: &mut Option<ProseBuilder>,
    blocks: &mut Vec<TextBlock>,
    styles: &mut Vec<BookBlockStyle>,
) {
    if let Some(builder) = current.take() {
        let (block, style) = builder.finish();
        blocks.push(block);
        styles.push(style);
    }
}

fn lines_adjacent(previous: &BookLine, next: &BookLine) -> bool {
    let height = previous.height.max(next.height).max(1.0);
    let gap = next.rect.y0 - previous.rect.y1;
    if gap < -0.5 * height || gap > height * 1.6 {
        return false;
    }
    let overlap = previous.rect.x1.min(next.rect.x1) - previous.rect.x0.max(next.rect.x0);
    if overlap > 0.0 {
        return true;
    }
    let horizontal_gap = if previous.rect.x1 < next.rect.x0 {
        next.rect.x0 - previous.rect.x1
    } else if next.rect.x1 < previous.rect.x0 {
        previous.rect.x0 - next.rect.x1
    } else {
        0.0
    };
    horizontal_gap <= height * 2.0
}

fn code_block(lines: &[BookLine]) -> (TextBlock, BookBlockStyle) {
    let block_x0 = lines
        .iter()
        .map(|line| line.rect.x0)
        .fold(f32::MAX, f32::min);
    let mut char_widths: Vec<f32> = Vec::new();
    for line in lines {
        for word in &line.words {
            let chars = word.text.chars().count();
            if chars > 0 && word.style.monospace {
                let width = word.rect.width() / chars as f32;
                if width > 0.0 {
                    char_widths.push(width);
                }
            }
        }
    }
    char_widths.sort_by(f32::total_cmp);
    let char_width = char_widths
        .get(char_widths.len() / 2)
        .copied()
        .unwrap_or(6.0);

    let mut text_lines = Vec::new();
    for line in lines {
        let mut out = String::new();
        for word in &line.words {
            let column = ((word.rect.x0 - block_x0) / char_width).round().max(0.0) as usize;
            let current = out.chars().count();
            if column > current {
                for _ in current..column {
                    out.push(' ');
                }
            } else if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            out.push_str(&word.text);
        }
        text_lines.push(out);
    }

    let rect = lines
        .iter()
        .map(|line| line.rect)
        .reduce(|a, b| a.union(&b))
        .expect("a code block has lines");
    let chars: usize = lines.iter().map(|line| line.chars).sum();
    let bold_chars: usize = lines.iter().map(|line| line.bold_chars).sum();
    let mono_chars: usize = lines.iter().map(|line| line.mono_chars).sum();
    let max_font_size = lines
        .iter()
        .map(|line| line.max_font_size)
        .fold(0.0_f32, f32::max);
    let style = BookBlockStyle {
        max_font_size,
        bold_share: share(bold_chars, chars),
        monospace_share: share(mono_chars, chars),
        line_count: lines.len(),
    };
    (
        TextBlock {
            id: 0,
            rect,
            text: text_lines.join("\n"),
            kind: BlockKind::Code,
            translation: None,
        },
        style,
    )
}

fn group_lines(words: Vec<Word>) -> Vec<Vec<Word>> {
    let mut lines: Vec<(Rect, Vec<Word>)> = Vec::new();
    for word in words {
        let joins = lines
            .last()
            .is_some_and(|(rect, _)| same_line(rect, &word.rect));
        if joins {
            let (rect, collected) = lines.last_mut().expect("checked above");
            *rect = rect.union(&word.rect);
            collected.push(word);
        } else {
            lines.push((word.rect, vec![word]));
        }
    }
    lines
        .into_iter()
        .map(|(_, mut collected)| {
            collected.sort_by(|a, b| {
                a.rect
                    .x0
                    .partial_cmp(&b.rect.x0)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            collected
        })
        .collect()
}

fn is_drop_cap_token(word: &Word, body_font_size: f32) -> bool {
    let single_letter = word.text.chars().count() == 1
        && word.text.chars().next().is_some_and(|ch| ch.is_alphabetic());
    single_letter
        && body_font_size > 0.0
        && word_font_size(word) > body_font_size * 1.8
}

fn line_stats(words: &[Word], body_font_size: f32) -> (usize, usize, usize, f32) {
    let mut chars = 0usize;
    let mut bold_chars = 0usize;
    let mut mono_chars = 0usize;
    let mut max_font_size = 0.0f32;
    for word in words {
        let count = word.text.chars().count().max(1);
        chars += count;
        if word.style.bold {
            bold_chars += count;
        }
        if word.style.monospace {
            mono_chars += count;
        }
        if !is_drop_cap_token(word, body_font_size) {
            max_font_size = max_font_size.max(word_font_size(word));
        }
    }
    (chars, bold_chars, mono_chars, max_font_size)
}

fn word_font_size(word: &Word) -> f32 {
    if word.style.font_size > 0.0 {
        word.style.font_size
    } else {
        word.rect.height()
    }
}

fn share(part: usize, total: usize) -> f32 {
    if total == 0 {
        0.0
    } else {
        part as f32 / total as f32
    }
}

fn weighted_median(mut samples: Vec<(f32, usize)>) -> f32 {
    samples.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: usize = samples.iter().map(|(_, weight)| *weight).sum();
    if total == 0 {
        return DEFAULT_BODY_FONT_SIZE;
    }
    let mut seen = 0usize;
    for (size, weight) in samples {
        seen += weight;
        if seen * 2 >= total {
            return size;
        }
    }
    DEFAULT_BODY_FONT_SIZE
}

/// Re-exported so tests and callers can classify blocks with the same style
/// contract the pipeline uses.
pub use headings::is_code_style;
