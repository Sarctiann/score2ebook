//! Text: blocks, reading order, absorption into score regions and figure
//! anchoring.

use crate::model::{BlockKind, Rect, Region, TextBlock};
use crate::pdf::Word;

/// Where a figure lands relative to the prose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowItem {
    Text { block: usize },
    Figure { region: usize },
}

/// Words to lines to blocks. No absorption here: `regions::build_regions` needs
/// the raw blocks to see obstructions.
pub fn build_blocks(words: Vec<Word>, page_size: (f32, f32)) -> Vec<TextBlock> {
    let mut lines: Vec<TextBlock> = Vec::new();

    for word in words {
        let joins = lines.last().is_some_and(|line| same_line(&line.rect, &word.rect));
        if joins {
            let line = lines.last_mut().expect("checked above");
            line.rect = line.rect.union(&word.rect);
            line.text.push(' ');
            line.text.push_str(&word.text);
        } else {
            lines.push(TextBlock {
                rect: word.rect,
                text: word.text,
                kind: BlockKind::Prose,
            });
        }
    }

    let mut blocks: Vec<TextBlock> = Vec::new();
    for line in lines {
        let continues = blocks.last().is_some_and(|block| {
            let gap = line.rect.y0 - block.rect.y1;
            // A negative gap means the next line sits *above* this block: content
            // stream order is not reading order, so never merge upwards.
            (0.0..=line.rect.height() * 0.75).contains(&gap)
                && (line.rect.x0 - block.rect.x0).abs() <= line.rect.height()
        });
        if continues {
            let block = blocks.last_mut().expect("checked above");
            block.rect = block.rect.union(&line.rect);
            block.text.push(' ');
            block.text.push_str(&line.text);
        } else {
            blocks.push(line);
        }
    }

    for block in &mut blocks {
        block.kind = classify(block, page_size);
    }
    blocks
}

/// Drops the blocks whose centre fell inside a score region: those are chord
/// symbols, lyrics, dynamics, not prose.
pub fn absorb(blocks: Vec<TextBlock>, regions: &[Region]) -> Vec<TextBlock> {
    blocks
        .into_iter()
        .filter(|block| {
            let (cx, cy) = block.rect.centre();
            !regions.iter().any(|region| {
                cx >= region.rect.x0
                    && cx <= region.rect.x1
                    && cy >= region.rect.y0
                    && cy <= region.rect.y1
            })
        })
        .collect()
}

/// Column-aware reading order: all of column 1, then column 2.
pub fn order(blocks: &[TextBlock], columns: &[Rect]) -> Vec<usize> {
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

pub fn anchor_figures(
    blocks: &[TextBlock],
    order: &[usize],
    regions: &[Region],
) -> Vec<FlowItem> {
    let mut placed = vec![false; regions.len()];
    let mut flow = Vec::new();

    for &index in order {
        flow.push(FlowItem::Text { block: index });

        let Some(reference) = parse_example(&blocks[index].text) else {
            continue;
        };
        if let Some(region_index) = regions.iter().position(|region| {
            region
                .caption
                .as_deref()
                .and_then(parse_example)
                .is_some_and(|caption| caption == reference)
        }) {
            if !placed[region_index] {
                flow.push(FlowItem::Figure {
                    region: region_index,
                });
                placed[region_index] = true;
            }
        }
    }

    for (region_index, _) in regions.iter().enumerate() {
        if !placed[region_index] {
            flow.push(FlowItem::Figure {
                region: region_index,
            });
        }
    }

    flow
}

fn same_line(line: &Rect, word: &Rect) -> bool {
    let overlap = (line.y1.min(word.y1) - line.y0.max(word.y0)).max(0.0);
    let shortest = line.height().min(word.height()).max(f32::EPSILON);
    let same_baseline = overlap / shortest >= 0.5;
    // A wide horizontal gap is a column gutter, not a space: never merge across.
    let gap = word.x0 - line.x1;
    let contiguous = gap <= 2.0 * line.height().max(6.0);
    same_baseline && contiguous
}

fn classify(block: &TextBlock, page_size: (f32, f32)) -> BlockKind {
    let text = block.text.trim();
    if is_caption(text) {
        return BlockKind::Caption;
    }
    let (_, page_height) = page_size;
    if block.rect.y0 < page_height * 0.15 && is_all_caps(text) {
        return BlockKind::Heading;
    }
    if block.rect.y0 > page_height * 0.88 && block.rect.x0 < page_size.0 * 0.20 {
        return BlockKind::Footnote;
    }
    BlockKind::Prose
}

fn is_all_caps(text: &str) -> bool {
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
    letters.len() >= 3 && letters.iter().all(|c| c.is_uppercase())
}

/// Parses `Ejemplo N-M` (any case, hyphen or en dash) anywhere in the text.
fn parse_example(text: &str) -> Option<(u32, u32)> {
    let lower = text.to_lowercase();
    let start = lower.find("ejemplo")?;
    scan_numbers(&lower[start + "ejemplo".len()..]).map(|(chapter, number, _)| (chapter, number))
}

/// A whole line that is nothing but `Ejemplo N-M` is a caption, not a citation.
fn is_caption(text: &str) -> bool {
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
