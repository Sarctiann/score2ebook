//! Text: blocks, reading order, absorption into score regions and figure
//! anchoring.

use crate::model::{BlockKind, FlowRef, Page, Rect, Region, RegionKind, TextBlock};
use crate::pdf::Word;

/// Where a figure lands relative to the prose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowItem {
    Text { block: usize },
    Figure { region: usize },
}

/// A heading line is at least this fraction of the page height: 2.2% is 17.4 pt
/// on this book's 792 pt pages, below the 22 pt titles and above the 9 pt
/// running headers.
const HEADING_MIN_FRACTION: f32 = 0.022;
/// A chapter label may be only slightly taller than the body: OCR line boxes
/// are tight, unlike vector boxes that include ascent and descent.
const HEADING_BODY_RATIO: f32 = 1.25;
/// A line this much shorter than a title that started the block is body text,
/// even when the body itself is set large.
const TITLE_SPLIT_RATIO: f32 = 0.85;
/// Chapter and part titles live in the top 15% of the page.
const HEADING_BAND: f32 = 0.15;
/// Running headers sit tighter to the edge than any body text.
const RUNNING_HEADER_BAND: f32 = 0.06;

/// Words to lines to blocks. No absorption here: `regions::build_regions` needs
/// the raw blocks to see obstructions.
pub fn build_blocks(words: Vec<Word>, page_size: (f32, f32)) -> Vec<TextBlock> {
    let words = absorb_drop_caps(words);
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

    let min_heading_height = page_size.1 * HEADING_MIN_FRACTION;

    // Content-stream order is not reading order: words of one line may arrive
    // right-to-left, so sort them before joining.
    let lines: Vec<(TextBlock, f32)> = lines
        .into_iter()
        .map(|(rect, mut collected)| {
            collected.sort_by(|a, b| {
                a.rect
                    .x0
                    .partial_cmp(&b.rect.x0)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            let text_height = if is_letter_spaced(&collected) {
                rect.height()
            } else {
                median_word_height(&collected)
            };
            let large = text_height >= min_heading_height;
            let text = line_text(&collected, large);
            let (text, kind) = match strip_list_marker(&text) {
                Some(stripped) => (stripped, BlockKind::ListItem),
                None => (text, BlockKind::Prose),
            };
            (
                TextBlock {
                    id: 0,
                    rect,
                    text,
                    kind,
                    translation: None,
                },
                text_height,
            )
        })
        .collect();

    let mut blocks: Vec<TextBlock> = Vec::new();
    let mut min_heights: Vec<f32> = Vec::new();
    let mut line_counts: Vec<usize> = Vec::new();
    let mut title_starts: Vec<bool> = Vec::new();
    let mut title_heights: Vec<f32> = Vec::new();

    for (line, line_height) in lines
        .into_iter()
        .filter(|(line, _)| line.text.chars().any(|ch| ch.is_alphanumeric()))
    {
        let tall = line_height >= min_heading_height;
        let first_title_height = title_heights.last().copied().unwrap_or(0.0);
        let continues = line.kind != BlockKind::ListItem
            && !(title_starts.last().copied().unwrap_or(false)
                && line_height < first_title_height * TITLE_SPLIT_RATIO)
            && blocks.last().is_some_and(|block| {
                let gap = line.rect.y0 - block.rect.y1;
                // A negative gap means the next line sits *above* this block: never
                // merge upwards.
                let gap_ok = (0.0..=line_height * 0.75).contains(&gap);
                // Centred headings indent their second line; allow a wider x
                // shift when both lines are title-sized.
                let tall = line_height >= min_heading_height
                    && min_heights
                        .last()
                        .is_some_and(|other| *other >= min_heading_height);
                let tolerance = if tall {
                    line_height * 3.0
                } else {
                    line_height * 1.5
                };
                let indent = (line.rect.x0 - block.rect.x0).abs() <= tolerance;
                // A wrapped list item is indented past its bullet; a new
                // paragraph starts on the same left edge.
                let continuation = block.kind == BlockKind::ListItem
                    && line.rect.x0 > block.rect.x0 + line_height * 0.5;

                gap_ok
                    && if block.kind == BlockKind::ListItem {
                        continuation
                    } else {
                        indent
                    }
            });
        if continues {
            let block = blocks.last_mut().expect("checked above");
            block.rect = block.rect.union(&line.rect);
            block.text.push(' ');
            block.text.push_str(&line.text);

            let min = min_heights.last_mut().expect("checked above");
            *min = min.min(line_height);
            *line_counts.last_mut().expect("checked above") += 1;
        } else {
            min_heights.push(line_height);
            line_counts.push(1);
            title_starts.push(tall);
            title_heights.push(if tall { line_height } else { 0.0 });
            blocks.push(line);
        }
    }

    let body_height = median_prose_height(&blocks, &min_heights);
    for index in 0..blocks.len() {
        if blocks[index].kind == BlockKind::ListItem {
            continue;
        }
        blocks[index].kind = classify(
            &blocks[index],
            page_size,
            line_counts[index],
            min_heights[index],
            body_height,
        );
    }

    if body_height > 0.0 {
        for index in 0..blocks.len() {
            if blocks[index].kind != BlockKind::Prose || line_counts[index] > 3 {
                continue;
            }
            if min_heights[index] < body_height * 1.15 {
                continue;
            }
            let text = blocks[index].text.trim();
            let first_word = text.split_whitespace().next().unwrap_or("");
            let starts_sentence = text
                .chars()
                .find(|ch| ch.is_alphanumeric())
                .is_some_and(|ch| ch.is_uppercase());
            if text.chars().count() > 90
                || text.ends_with(['.', ',', ';', ':'])
                || !text.chars().any(|ch| ch.is_lowercase())
                || first_word.chars().count() <= 1
                || !starts_sentence
            {
                continue;
            }
            blocks[index].kind = BlockKind::Subheading;
        }
    }

    for block in blocks.iter_mut() {
        if block.kind == BlockKind::Heading {
            if let Some(title) = canonical_heading(&block.text) {
                block.text = title;
            }
        }
        fix_leading_article(&mut block.text);
    }

    let mut blocks = dedupe(blocks);
    for (index, block) in blocks.iter_mut().enumerate() {
        block.id = index as u32 + 1;
    }
    blocks
}

/// Strips a leading bullet or `N.`/`N)` marker. The marker is furniture: the
/// list holds the text alone.
pub(crate) fn strip_list_marker(text: &str) -> Option<String> {
    let trimmed = text.trim_start();
    let mut chars = trimmed.chars();
    let first = chars.next()?;

    if matches!(
        first,
        '\u{2022}'
            | '\u{25d7}'
            | '\u{25b2}'
            | '\u{25bc}'
            | '\u{25aa}'
            | '\u{2013}'
            | '-'
            | '\u{00b7}'
    ) {
        return Some(chars.as_str().trim_start().to_owned());
    }

    let digits = trimmed.chars().take_while(|ch| ch.is_ascii_digit()).count();
    if digits > 0 && digits <= 3 {
        let rest = &trimmed[digits..];
        if rest.starts_with(". ") || rest.starts_with(") ") {
            return Some(rest[2..].trim_start().to_owned());
        }
    }

    None
}

fn median_prose_height(blocks: &[TextBlock], heights: &[f32]) -> f32 {
    let mut values: Vec<f32> = blocks
        .iter()
        .zip(heights)
        .filter(|(block, _)| block.kind == BlockKind::Prose && block.text.chars().count() >= 120)
        .map(|(_, height)| *height)
        .collect();
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    values[values.len() / 2]
}

/// Height of the line's body glyphs. A drop cap is a one-letter word several
/// lines tall; it must not make the whole line look like a title.
pub(crate) fn median_word_height(words: &[Word]) -> f32 {
    let mut heights: Vec<f32> = words
        .iter()
        .filter(|word| word.text.chars().count() >= 2)
        .map(|word| word.rect.height())
        .collect();
    if heights.is_empty() {
        heights = words.iter().map(|word| word.rect.height()).collect();
    }
    if heights.is_empty() {
        return 0.0;
    }
    heights.sort_by(f32::total_cmp);
    heights[heights.len() / 2]
}

/// A page-top title is typeset as spaced-out capitals: one word per character
/// with real word gaps ~2.5× the letter gaps. Rebuild the words from those gaps
/// only for large lines; prose keeps a single space.
pub(crate) fn line_text(words: &[Word], large: bool) -> String {
    let spaced = large && is_letter_spaced(words);

    if !spaced {
        return words
            .iter()
            .map(|word| word.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
    }

    let gaps: Vec<f32> = words
        .windows(2)
        .map(|pair| pair[1].rect.x0 - pair[0].rect.x1)
        .collect();
    let mut sorted = gaps.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    // Word gaps run 2-2.5x the letter gaps, but the rebuild transiently narrows
    // some of them (a capital A followed by D, say). Halfway above the letter
    // gap is enough to tell them apart; twice the median put real word gaps on
    // the wrong side in `TEORÍA DEL JAZZ`.
    let threshold = sorted[sorted.len() / 2] * 1.5;

    let mut text = String::new();
    for (index, word) in words.iter().enumerate() {
        if index > 0 && gaps[index - 1] > threshold {
            text.push(' ');
        }
        text.push_str(&word.text);
    }
    text
}

/// A letter-spaced title arrives as mostly one-character tokens; MuPDF
/// sometimes groups two or three (`AT`), so allow short tokens as long as
/// single characters dominate. A line of real words has few singles.
pub(crate) fn is_letter_spaced(words: &[Word]) -> bool {
    if words.len() < 4 {
        return false;
    }
    let short = words.iter().all(|word| word.text.chars().count() <= 4);
    let singles = words
        .iter()
        .filter(|word| word.text.chars().count() == 1)
        .count();
    short && singles * 2 >= words.len()
}

/// Some books carry a duplicated text layer: the same words twice, a few points
/// apart. Left alone they produce two captions or two paragraphs in the EPUB.
fn dedupe(blocks: Vec<TextBlock>) -> Vec<TextBlock> {
    let mut kept: Vec<TextBlock> = Vec::new();
    for block in blocks {
        let text = normalise(&block.text);
        let duplicate = !text.is_empty()
            && kept.iter().any(|other| {
                normalise(&other.text) == text && overlap_ratio(&other.rect, &block.rect) > 0.5
            });
        if !duplicate {
            kept.push(block);
        }
    }
    kept
}

fn normalise(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn overlap_ratio(a: &Rect, b: &Rect) -> f32 {
    let width = a.x1.min(b.x1) - a.x0.max(b.x0);
    let height = a.y1.min(b.y1) - a.y0.max(b.y0);
    if width <= 0.0 || height <= 0.0 {
        return 0.0;
    }
    let intersection = width * height;
    intersection / a.area().min(b.area()).max(f32::EPSILON)
}

/// Drops the blocks that belong to a score: the ones whose centre fell inside a
/// region, and the notation labels that straddle a crop edge (`4a justa` sits a
/// few points inside the staff crop). Captions never go with a score: they are
/// text by definition. A figure is the opposite: it owns every block it covers,
/// captions included.
pub fn absorb(blocks: Vec<TextBlock>, regions: &[Region]) -> (Vec<TextBlock>, Vec<TextBlock>) {
    let mut kept = Vec::new();
    let mut dropped = Vec::new();

    for block in blocks {
        let in_figure = regions
            .iter()
            .any(|region| region.kind == RegionKind::Figure && region.rect.intersects(&block.rect));
        if !in_figure && (block.kind == BlockKind::Caption || !belongs_to_score(&block, regions)) {
            kept.push(block);
        } else {
            dropped.push(block);
        }
    }

    (kept, dropped)
}

/// Book-mode absorption: only figure regions own blocks, by centre, and
/// captions/running headers are never absorbed.
pub fn absorb_book(blocks: Vec<TextBlock>, regions: &[Region]) -> (Vec<TextBlock>, Vec<TextBlock>) {
    let mut kept = Vec::new();
    let mut dropped = Vec::new();
    for block in blocks {
        let protected = matches!(
            block.kind,
            BlockKind::Caption | BlockKind::RunningHeader | BlockKind::Code
        );
        let owned = !protected
            && regions.iter().any(|region| {
                region.kind == RegionKind::Figure && centre_inside(region.rect, block.rect)
            });
        if owned {
            dropped.push(block);
        } else {
            kept.push(block);
        }
    }
    (kept, dropped)
}

fn centre_inside(outer: Rect, inner: Rect) -> bool {
    let (cx, cy) = inner.centre();
    cx >= outer.x0 && cx <= outer.x1 && cy >= outer.y0 && cy <= outer.y1
}

/// Book reading flow: figures/formulas are placed between the text blocks
/// above/left and below/right of them, without the music example anchor rule.
pub fn book_flow(blocks: &[TextBlock], order: &[usize], regions: &[Region]) -> Vec<FlowItem> {
    let mut flow: Vec<FlowItem> = order
        .iter()
        .copied()
        .filter(|&index| blocks[index].kind != BlockKind::RunningHeader)
        .map(|block| FlowItem::Text { block })
        .collect();

    let mut region_indices: Vec<usize> = (0..regions.len()).collect();
    region_indices.sort_by(|&a, &b| {
        regions[a]
            .rect
            .y0
            .partial_cmp(&regions[b].rect.y0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                regions[a]
                    .rect
                    .x0
                    .partial_cmp(&regions[b].rect.x0)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });

    for region_index in region_indices {
        let region = &regions[region_index];
        let mut insert_at = flow.len();
        for (position, item) in flow.iter().enumerate() {
            let after = match *item {
                FlowItem::Text { block } => block_after_region(&blocks[block], region),
                FlowItem::Figure { region: other } => region_after_region(&regions[other], region),
            };
            if after == Some(true) {
                insert_at = position;
                break;
            }
        }
        flow.insert(
            insert_at,
            FlowItem::Figure {
                region: region_index,
            },
        );
    }

    // An attached caption follows its figure even when it sits in a side
    // column to the left/above of the region.
    for region_index in 0..regions.len() {
        let Some(caption) = regions[region_index]
            .caption
            .as_deref()
            .map(str::trim)
            .filter(|caption| !caption.is_empty())
        else {
            continue;
        };
        let Some(region_at) = flow
            .iter()
            .position(|item| *item == FlowItem::Figure { region: region_index })
        else {
            continue;
        };
        let Some(caption_at) = flow.iter().position(|item| match *item {
            FlowItem::Text { block } => blocks[block].text.trim() == caption,
            _ => false,
        }) else {
            continue;
        };
        if caption_at == region_at + 1 {
            continue;
        }
        let item = flow.remove(caption_at);
        let insert_at = if caption_at < region_at {
            region_at
        } else {
            region_at + 1
        };
        flow.insert(insert_at, item);
    }
    flow
}

fn block_after_region(block: &TextBlock, region: &Region) -> Option<bool> {
    let horizontal = overlap_len(block.rect.x0, block.rect.x1, region.rect.x0, region.rect.x1);
    let vertical = overlap_len(block.rect.y0, block.rect.y1, region.rect.y0, region.rect.y1);
    let min_height = block
        .rect
        .height()
        .min(region.rect.height())
        .max(f32::EPSILON);
    if horizontal <= 0.0 && vertical < min_height * 0.5 {
        return None;
    }
    if horizontal > 0.0 {
        if block.rect.y1 <= region.rect.y0 + 0.5 {
            return Some(false);
        }
        if block.rect.y0 >= region.rect.y1 - 0.5 {
            return Some(true);
        }
    }
    if vertical > 0.0 {
        if block.rect.x1 <= region.rect.x0 + 0.5 {
            return Some(false);
        }
        if block.rect.x0 >= region.rect.x1 - 0.5 {
            return Some(true);
        }
    }
    let (block_x, block_y) = block.rect.centre();
    let (region_x, region_y) = region.rect.centre();
    if (block_y - region_y).abs() > 1.0 {
        return Some(block_y > region_y);
    }
    Some(block_x > region_x)
}

fn region_after_region(other: &Region, region: &Region) -> Option<bool> {
    let horizontal = overlap_len(other.rect.x0, other.rect.x1, region.rect.x0, region.rect.x1);
    let vertical = overlap_len(other.rect.y0, other.rect.y1, region.rect.y0, region.rect.y1);
    let min_height = other
        .rect
        .height()
        .min(region.rect.height())
        .max(f32::EPSILON);
    if horizontal <= 0.0 && vertical < min_height * 0.5 {
        return None;
    }
    if horizontal > 0.0 {
        if other.rect.y1 <= region.rect.y0 + 0.5 {
            return Some(false);
        }
        if other.rect.y0 >= region.rect.y1 - 0.5 {
            return Some(true);
        }
    }
    if vertical > 0.0 {
        if other.rect.x1 <= region.rect.x0 + 0.5 {
            return Some(false);
        }
        if other.rect.x0 >= region.rect.x1 - 0.5 {
            return Some(true);
        }
    }
    let (other_x, other_y) = other.rect.centre();
    let (region_x, region_y) = region.rect.centre();
    if (other_y - region_y).abs() > 1.0 {
        return Some(other_y > region_y);
    }
    Some(other_x > region_x)
}

fn overlap_len(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    (a1.min(b1) - a0.max(b0)).max(0.0)
}

/// Recomputes which blocks the page's regions own and puts every block back in
/// reading order. Blocks a region covers move to `absorbed`; the rest stay in
/// `text`. Region edits call this so a new, moved, removed or reclassified
/// region takes effect without re-detecting the page.
pub fn reabsorb(page: &mut Page) {
    let mut blocks = std::mem::take(&mut page.text);
    blocks.extend(std::mem::take(&mut page.absorbed));
    let order = order(&blocks, &page.columns);
    let blocks: Vec<_> = order
        .into_iter()
        .map(|index| blocks[index].clone())
        .collect();
    let (kept, dropped) = absorb(blocks, &page.regions);
    page.text = kept;
    page.absorbed_blocks = dropped.len() as u32;
    page.absorbed = dropped;
}

/// Book-mode reabsorption after a structural edit.
///
/// Figures and formula crops own the blocks whose centre falls inside them;
/// captions, running headers and code listings stay text. Unlike the music
/// pass, a kept formula does not give its glyphs back to the page, and a
/// caption near a figure is never swallowed by it.
pub fn reabsorb_book(page: &mut Page) {
    let mut blocks = std::mem::take(&mut page.text);
    blocks.extend(std::mem::take(&mut page.absorbed));
    let order = order(&blocks, &page.columns);
    let blocks: Vec<_> = order
        .into_iter()
        .map(|index| blocks[index].clone())
        .collect();
    let (kept, dropped) = absorb_book_owned(blocks, &page.regions);
    page.text = kept;
    page.absorbed_blocks = dropped.len() as u32;
    page.absorbed = dropped;
}

/// Reabsorbs with the music or book ownership rules for the project mode.
pub fn reabsorb_for(page: &mut Page, book: bool) {
    if book {
        reabsorb_book(page);
    } else {
        reabsorb(page);
    }
}

fn absorb_book_owned(blocks: Vec<TextBlock>, regions: &[Region]) -> (Vec<TextBlock>, Vec<TextBlock>) {
    let mut kept = Vec::new();
    let mut dropped = Vec::new();
    for block in blocks {
        let protected = matches!(
            block.kind,
            BlockKind::Caption | BlockKind::RunningHeader | BlockKind::Code
        );
        let owned = !protected
            && regions.iter().any(|region| {
                matches!(region.kind, RegionKind::Figure | RegionKind::Formula)
                    && centre_inside(region.rect, block.rect)
            });
        if owned {
            dropped.push(block);
        } else {
            kept.push(block);
        }
    }
    (kept, dropped)
}

fn belongs_to_score(block: &TextBlock, regions: &[Region]) -> bool {
    let (cx, cy) = block.rect.centre();

    regions
        .iter()
        .filter(|region| region.kind == RegionKind::Score)
        .any(|region| {
            let centre_inside = cx >= region.rect.x0
                && cx <= region.rect.x1
                && cy >= region.rect.y0
                && cy <= region.rect.y1;
            if centre_inside {
                return true;
            }

            let horizontal = block.rect.x1.min(region.rect.x1) - block.rect.x0.max(region.rect.x0);
            let vertical = block.rect.y1.min(region.rect.y1) - block.rect.y0.max(region.rect.y0);
            let mostly_horizontal = horizontal / block.rect.width().max(f32::EPSILON) > 0.5;
            let straddles = vertical / block.rect.height().max(f32::EPSILON) >= 0.25;

            mostly_horizontal && straddles
        })
}

/// Keeps `Region.caption` in step with a translated or edited caption block.
/// `old_texts` and `new_texts` are the caption blocks of one page before and
/// after the change, in the same order. Regions whose caption did not match
/// the old block text are left alone.
pub fn sync_caption_region(page: &mut Page, old_texts: &[String], new_texts: &[String]) {
    for (old, new) in old_texts.iter().zip(new_texts) {
        let old = old.trim();
        if old.is_empty() || old == new.trim() {
            continue;
        }
        for region in &mut page.regions {
            if region.caption.as_deref().map(str::trim) == Some(old) {
                region.caption = Some(new.trim().to_owned());
            }
        }
    }
}

/// Column-aware reading order: all of column 1, then column 2.
///
/// A column that holds a single block is not a column: it is a margin caption
/// or a stray label, and finishing it before the body would put its figure at
/// the top of the page. Those pages fall back to top-to-bottom order.
pub fn order(blocks: &[TextBlock], columns: &[Rect]) -> Vec<usize> {
    const MIN_COLUMN_BLOCKS: usize = 2;

    let mut indexed: Vec<(usize, usize, u32)> = blocks
        .iter()
        .enumerate()
        .map(|(index, block)| {
            let (cx, _) = block.rect.centre();
            let column = columns
                .iter()
                .position(|rect| cx >= rect.x0 && cx <= rect.x1)
                .unwrap_or(0);
            (index, column, 0)
        })
        .collect();

    let mut counts = vec![0usize; columns.len().max(1)];
    for (_, column, _) in &indexed {
        counts[*column] += 1;
    }
    let sparse_column = counts
        .iter()
        .any(|&count| count > 0 && count < MIN_COLUMN_BLOCKS);
    if sparse_column {
        for item in &mut indexed {
            item.1 = 0;
        }
    }

    indexed.sort_by(|a, b| {
        let (a_block, b_block) = (&blocks[a.0], &blocks[b.0]);
        a.1.cmp(&b.1)
            .then(
                a_block
                    .rect
                    .y0
                    .partial_cmp(&b_block.rect.y0)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
            .then(
                a_block
                    .rect
                    .x0
                    .partial_cmp(&b_block.rect.x0)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
    });

    indexed.into_iter().map(|(index, _, _)| index).collect()
}

pub fn anchor_figures(blocks: &[TextBlock], order: &[usize], regions: &[Region]) -> Vec<FlowItem> {
    let mut placed = vec![false; regions.len()];
    let mut consumed = vec![false; blocks.len()];
    let mut flow = Vec::new();

    for &index in order {
        if consumed[index] {
            continue;
        }
        flow.push(FlowItem::Text { block: index });

        let Some(reference) = parse_example(&blocks[index].text) else {
            continue;
        };
        let Some(region_index) = regions.iter().position(|region| {
            region
                .caption
                .as_deref()
                .and_then(parse_example)
                .is_some_and(|caption| caption == reference)
        }) else {
            continue;
        };
        if placed[region_index] {
            continue;
        }

        // The caption belongs to the example, not to its reading position above
        // the staff: emit it right before the image, and only once. When nothing
        // cites the example, the caption is the block being visited: it has just
        // been pushed, so do not push it a second time.
        if let Some(caption_index) = blocks.iter().position(|block| {
            block.kind == BlockKind::Caption
                && parse_example(&block.text).is_some_and(|caption| caption == reference)
        }) {
            if caption_index != index && !consumed[caption_index] {
                flow.push(FlowItem::Text {
                    block: caption_index,
                });
                consumed[caption_index] = true;
            }
        }

        flow.push(FlowItem::Figure {
            region: region_index,
        });
        placed[region_index] = true;
    }

    // Uncited figures land after the last paragraph above them, not at the end
    // of the page.
    for (region_index, region) in regions.iter().enumerate() {
        if placed[region_index] {
            continue;
        }
        let insert_at = flow
            .iter()
            .position(|item| match item {
                FlowItem::Text { block } => {
                    let block = &blocks[*block];
                    block.rect.y0 > region.rect.y1
                        && block.rect.x1 > region.rect.x0
                        && block.rect.x0 < region.rect.x1
                }
                FlowItem::Figure { .. } => false,
            })
            .unwrap_or(flow.len());
        flow.insert(
            insert_at,
            FlowItem::Figure {
                region: region_index,
            },
        );
    }

    flow
}

/// Turn the saved page flow into the items the preview and the EPUB render.
///
/// `None` keeps the derived order. `Some` maps refs by id, drops duplicates and
/// stale refs, and merges any item the saved list misses at its derived
/// position, so edits never lose content. Running headers are furniture and
/// never enter the content flow.
pub fn resolve_flow(
    blocks: &[TextBlock],
    regions: &[Region],
    order: &[usize],
    saved: Option<&[FlowRef]>,
) -> Vec<FlowItem> {
    let book_regions = !regions.is_empty()
        && regions
            .iter()
            .all(|region| region.kind != RegionKind::Score);
    let derived: Vec<FlowItem> = if book_regions {
        book_flow(blocks, order, regions)
    } else {
        anchor_figures(blocks, order, regions)
    }
    .into_iter()
    .filter(|item| match item {
        FlowItem::Text { block } => blocks[*block].kind != BlockKind::RunningHeader,
        FlowItem::Figure { .. } => true,
    })
    .collect();

    let Some(saved) = saved else {
        return derived;
    };

    let mut flow: Vec<FlowItem> = Vec::new();
    for reference in saved {
        let item = match *reference {
            FlowRef::Text { block } => blocks
                .iter()
                .position(|candidate| candidate.id == block)
                .map(|index| FlowItem::Text { block: index }),
            FlowRef::Region { region } => regions
                .iter()
                .position(|candidate| candidate.id == region)
                .map(|index| FlowItem::Figure { region: index }),
        };
        if let Some(item) = item {
            let running_header = matches!(item, FlowItem::Text { block } if blocks[block].kind == BlockKind::RunningHeader);
            if !running_header && !flow.contains(&item) {
                flow.push(item);
            }
        }
    }

    for (index, item) in derived.iter().enumerate() {
        if flow.contains(item) {
            continue;
        }
        let insert_at = derived[..index]
            .iter()
            .rev()
            .find_map(|previous| flow.iter().position(|candidate| candidate == previous))
            .map(|position| position + 1)
            .or_else(|| {
                derived[index + 1..]
                    .iter()
                    .find_map(|next| flow.iter().position(|candidate| candidate == next))
            })
            .unwrap_or(flow.len());
        flow.insert(insert_at, *item);
    }

    flow
}

/// Drops flow references to blocks and regions that no longer exist, so an
/// edit that removes an item cannot leave the saved flow pointing at it.
pub fn prune_flow(page: &mut Page) {
    let Some(flow) = page.flow.take() else {
        return;
    };
    let blocks: std::collections::HashSet<u32> = page.text.iter().map(|block| block.id).collect();
    let regions: std::collections::HashSet<u32> =
        page.regions.iter().map(|region| region.id).collect();
    page.flow = Some(
        flow.into_iter()
            .filter(|reference| match reference {
                FlowRef::Text { block } => blocks.contains(block),
                FlowRef::Region { region } => regions.contains(region),
            })
            .collect(),
    );
}

/// A decorative initial is one tall letter sitting beside the first line. Left
/// alone, its box overlaps many lines and drags them into one scrambled block.
/// Take it out and glue it to the lowercase word it belongs to ("A" + "unque").
pub(crate) fn absorb_drop_caps(words: Vec<Word>) -> Vec<Word> {
    if words.len() < 3 {
        return words;
    }

    // Letter-spaced headings are piled with one-character words; measuring only
    // real words keeps their small boxes from lowering the median.
    let mut heights: Vec<f32> = words
        .iter()
        .filter(|word| word.text.chars().count() >= 2)
        .map(|word| word.rect.height())
        .collect();
    if heights.is_empty() {
        return words;
    }
    heights.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = heights[heights.len() / 2];
    if median <= 0.0 {
        return words;
    }

    let mut kept = Vec::with_capacity(words.len());
    let mut caps = Vec::new();
    let all = words.clone();
    for (index, word) in words.into_iter().enumerate() {
        let single = word.text.chars().count() == 1
            && word
                .text
                .chars()
                .next()
                .is_some_and(|ch| ch.is_alphabetic());
        if !single || word.rect.height() < median * 2.5 || word.rect.height() < 20.0 {
            kept.push(word);
            continue;
        }

        // A drop cap towers over the line it sits in; a lone letter of a title
        // (the "y" of a heading) is the same size as its neighbours. Compare
        // against the words to the right on the same vertical band: a nearby
        // page ornament can be taller without making the cap a title.
        let mut neighbours: Vec<f32> = all
            .iter()
            .enumerate()
            .filter(|(other_index, _)| *other_index != index)
            .filter(|(_, other)| {
                (other.rect.y1.min(word.rect.y1) - other.rect.y0.max(word.rect.y0)) > 0.0
            })
            .filter(|(_, other)| other.rect.x0 >= word.rect.x1)
            .map(|(_, other)| other.rect.height())
            .collect();
        if neighbours.is_empty() {
            neighbours = all
                .iter()
                .enumerate()
                .filter(|(other_index, _)| *other_index != index)
                .filter(|(_, other)| {
                    (other.rect.y1.min(word.rect.y1) - other.rect.y0.max(word.rect.y0)) > 0.0
                })
                .map(|(_, other)| other.rect.height())
                .collect();
        }
        neighbours.sort_by(f32::total_cmp);
        let neighbour = neighbours.get(neighbours.len() / 2).copied().unwrap_or(0.0);
        if neighbour > 0.0 && word.rect.height() >= neighbour * 2.0 {
            caps.push(word);
        } else {
            kept.push(word);
        }
    }

    for cap in caps {
        let mut candidates = Vec::new();
        for (index, word) in kept.iter().enumerate() {
            let overlap = word.rect.y1.min(cap.rect.y1) - word.rect.y0.max(cap.rect.y0);
            // The cap's own line starts below its top; a heading may end just
            // past that top, so exclude anything that starts above it.
            if overlap <= 0.0 || word.rect.y0 < cap.rect.y0 {
                continue;
            }
            let lower = word.text.chars().next().is_some_and(|ch| ch.is_lowercase());
            if lower {
                candidates.push(index);
            }
        }
        // The cap belongs to the leftmost word of its first line. Comparing tops
        // picks a taller neighbour ("acordes" starts above "os" because of its
        // ascenders), so keep the top band first, then take the leftmost.
        let top = candidates
            .iter()
            .map(|&index| kept[index].rect.y0)
            .fold(f32::INFINITY, f32::min);
        let best = candidates
            .into_iter()
            .filter(|&index| kept[index].rect.y0 <= top + median)
            .min_by(|&a, &b| kept[a].rect.x0.total_cmp(&kept[b].rect.x0));
        if let Some(index) = best {
            kept[index].text = format!("{}{}", cap.text, kept[index].text);
        }
    }

    kept
}

pub(crate) fn same_line(line: &Rect, word: &Rect) -> bool {
    let overlap = (line.y1.min(word.y1) - line.y0.max(word.y0)).max(0.0);
    let shortest = line.height().min(word.height()).max(f32::EPSILON);
    let same_baseline = overlap / shortest >= 0.5;
    // A wide horizontal gap is a column gutter, not a space: never merge across.
    // A large negative gap means the word is far to the *left* (the stream came
    // from the right column first), so it is not a continuation either.
    let gap = word.x0 - line.x1;
    let tolerance = line.height().max(6.0);
    let contiguous = gap >= -0.5 * tolerance && gap <= 2.0 * tolerance;
    same_baseline && contiguous
}

fn classify(
    block: &TextBlock,
    page_size: (f32, f32),
    line_count: usize,
    min_line_height: f32,
    body_height: f32,
) -> BlockKind {
    let text = block.text.trim();
    if is_caption(text) {
        return BlockKind::Caption;
    }

    let (page_width, page_height) = page_size;
    let has_letters = text.chars().any(|ch| ch.is_alphabetic());
    let label = starts_chapter_label(text);
    let large = min_line_height >= page_height * HEADING_MIN_FRACTION
        || (label && body_height > 0.0 && min_line_height >= body_height * HEADING_BODY_RATIO);
    let title = is_all_caps(text) || label;

    if large && title && block.rect.y0 < page_height * HEADING_BAND {
        return BlockKind::Heading;
    }
    if has_letters && line_count == 1 && !large && block.rect.y0 < page_height * RUNNING_HEADER_BAND
    {
        return BlockKind::RunningHeader;
    }
    if block.rect.y0 > page_height * 0.88 && block.rect.x0 < page_width * 0.20 {
        return BlockKind::Footnote;
    }
    BlockKind::Prose
}

/// All capitals, with enough letters to rule out a lone index letter or a drop
/// cap.
fn is_all_caps(text: &str) -> bool {
    let letters: Vec<char> = text.chars().filter(|ch| ch.is_alphabetic()).collect();
    letters.len() >= 3 && letters.iter().all(|ch| ch.is_uppercase())
}

/// Several chapters typeset the number and the title on one mixed-case line
/// (`CAPÍTULO SIETE Las escalas bebop`). The label is what makes it a chapter.
fn starts_chapter_label(text: &str) -> bool {
    text.split_whitespace().next().is_some_and(is_chapter_label)
}

/// `capítulo` and `parte`, tolerant of one OCR edit and of missing accents.
fn is_chapter_label(word: &str) -> bool {
    chapter_label(word).is_some()
}

fn chapter_label(word: &str) -> Option<&'static str> {
    let folded = fold_accents(&word.to_lowercase());
    if folded == "parte" {
        Some("PARTE")
    } else if one_edit_apart(&folded, "capitulo") {
        Some("CAPÍTULO")
    } else {
        None
    }
}

/// Rewrites a recognised chapter/part label and the small-caps OCR signature
/// of its number: `CarítuLO DocE` becomes `CAPÍTULO DOCE`.
pub(crate) fn canonical_heading(text: &str) -> Option<String> {
    let mut words = text.split_whitespace();
    let label = chapter_label(words.next()?)?;
    let rest: Vec<&str> = words
        .filter(|word| word.chars().any(|ch| ch.is_alphanumeric()))
        .collect();

    let mut out = String::from(label);
    if rest.len() == 1 && has_mid_word_uppercase(rest[0]) {
        out.push(' ');
        out.push_str(&rest[0].to_uppercase());
    } else if !rest.is_empty() {
        out.push(' ');
        out.push_str(&rest.join(" "));
    }
    Some(out)
}

/// Tesseract reads the `l` of a paragraph-initial `El` as `!` on some scans.
fn fix_leading_article(text: &mut String) {
    if let Some(rest) = text.strip_prefix("E!") {
        if rest.chars().next().is_some_and(|ch| ch.is_whitespace()) {
            *text = format!("El{rest}");
        }
    }
}

/// Small caps read by OCR leave an uppercase after a lowercase (`DocE`).
fn has_mid_word_uppercase(word: &str) -> bool {
    let mut seen_lower = false;
    for ch in word.chars() {
        if ch.is_lowercase() {
            seen_lower = true;
        } else if ch.is_uppercase() && seen_lower {
            return true;
        }
    }
    false
}

fn fold_accents(text: &str) -> String {
    text.chars()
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

/// True when `a` and `b` differ by at most one substitution, insertion or
/// deletion.
fn one_edit_apart(a: &str, b: &str) -> bool {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > 1 {
        return false;
    }

    let (long, short) = if a.len() >= b.len() {
        (&a, &b)
    } else {
        (&b, &a)
    };
    let mut i = 0;
    let mut j = 0;
    let mut edits = 0;

    while i < long.len() && j < short.len() {
        if long[i] == short[j] {
            i += 1;
            j += 1;
            continue;
        }
        edits += 1;
        if edits > 1 {
            return false;
        }
        if long.len() == short.len() {
            i += 1;
            j += 1;
        } else {
            i += 1;
        }
    }

    edits + (long.len() - i) <= 1
}

/// Parses `Ejemplo N-M` (any case, hyphen or en dash) anywhere in the text.
fn parse_example(text: &str) -> Option<(u32, u32)> {
    let lower = text.to_lowercase();
    let start = lower.find("ejemplo")?;
    scan_numbers(&lower[start + "ejemplo".len()..]).map(|(chapter, number, _)| (chapter, number))
}

/// A whole line that is nothing but `Ejemplo N-M` is a caption, not a citation.
pub(crate) fn is_caption(text: &str) -> bool {
    let lower = text.trim().to_lowercase();
    let Some(rest) = lower.strip_prefix("ejemplo") else {
        return false;
    };
    scan_numbers(rest).is_some_and(|(_, _, tail)| tail.trim().is_empty())
}

fn scan_numbers(rest: &str) -> Option<(u32, u32, &str)> {
    let rest = rest.trim_start();
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    let chapter = rest[..digits].parse::<u32>().ok()?;

    let rest = rest[digits..].trim_start();
    let rest = rest.strip_prefix(['-', '–'])?;
    let rest = rest.trim_start();

    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    let number = rest[..digits].parse::<u32>().ok()?;

    Some((chapter, number, &rest[digits..]))
}
