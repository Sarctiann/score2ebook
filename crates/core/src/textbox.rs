//! Recovers the text inside a rectangle the user draws on the page.
//!
//! Detection misses text: a scanned page's OCR may drop a small paragraph, a
//! vector page may leave words outside every block, and outlined text has no
//! text layer at all. The box asks for exactly that area, with a deeper pass
//! than the page-level pipeline uses.

use anyhow::{bail, Result};
use image::imageops::{resize, FilterType};
use image::GrayImage;

use crate::model::{BlockKind, Page, PageKind, Rect, TextBlock};
use crate::ocr;
use crate::pdf::{PdfDoc, Word};
use crate::raster::{Raster, VECTOR_INK_THRESHOLD};
use crate::render;
use crate::scan;
use crate::textflow;

/// Smallest box, in PDF points, that can hold a text line.
pub const MIN_BOX_PT: f32 = 8.0;
/// Confidence floor for a targeted pass. Lower than the page pass's 40 because
/// the user asked for this area: a doubtful word is worth showing and editing.
pub const BOX_CONFIDENCE: f32 = 25.0;
/// A vector page with no text layer is rendered at this dpi for OCR.
pub const VECTOR_OCR_DPI: f32 = 400.0;

/// A crop of a page raster, upscaled for OCR, with the page point its top-left
/// corner sits at.
#[derive(Debug)]
pub struct Crop {
    pub raster: Raster,
    pub origin: (f32, f32),
}

/// What an insertion did: the first block that stayed in the text flow, and how
/// many blocks each side of the absorption split received.
#[derive(Debug)]
pub struct Insertion {
    pub first: Option<u32>,
    pub kept: usize,
    pub absorbed: usize,
    /// Existing blocks the box replaced.
    pub replaced: usize,
}

/// What one box did to the page: the grouped text, and how many existing
/// blocks it folded in whole or shortened.
#[derive(Debug, Default)]
pub struct Group {
    /// The group block's id when it stayed in the text flow.
    pub first: Option<u32>,
    /// One when absorption took the group into a crop.
    pub absorbed: usize,
    /// Blocks the box covered entirely: their text joined the group.
    pub merged: usize,
    /// Blocks the box cut: they kept the lines outside the box.
    pub split: usize,
    /// The box found no text at all, so it became one empty block.
    pub empty: bool,
}

/// Groups the text inside `rect` into one block and splits the blocks the box
/// cuts, as one edit.
///
/// A block the box covers entirely contributes its stored text. A block the box
/// cuts is re-read from its area — the PDF's words on a vector page, a deep OCR
/// pass on a scan — and the words inside the box move to the group while the
/// rest rebuild the block. Absorption applies afterwards, and the saved flow is
/// left alone: `resolve_flow` merges the group among the surviving items.
/// A box with no text anywhere becomes one empty block so the user can type it.
pub fn regroup(pdf: &PdfDoc, page: &mut Page, rect: Rect) -> Result<Group> {
    regroup_for(pdf, page, rect, false)
}

/// Regroups with the absorption rules of the project's detection mode.
pub fn regroup_for(pdf: &PdfDoc, page: &mut Page, rect: Rect, book: bool) -> Result<Group> {
    validate_rect(page, rect)?;

    let text = std::mem::take(&mut page.text);
    let absorbed = std::mem::take(&mut page.absorbed);
    let all: Vec<TextBlock> = text.iter().chain(&absorbed).cloned().collect();
    let next_id = all.iter().map(|block| block.id).max().unwrap_or(0) + 1;

    let vector_words: Option<Vec<Word>> = if page.kind == PageKind::Vector {
        Some(pdf.page(page.index as usize)?.words()?)
    } else {
        None
    };

    let mut pieces: Vec<(Rect, String, BlockKind)> = Vec::new();
    let mut inside_words: Vec<Word> = Vec::new();
    let mut merged = 0usize;
    let mut split = 0usize;
    let mut text_slots: Vec<Option<TextBlock>> = text.clone().into_iter().map(Some).collect();
    let mut absorbed_slots: Vec<Option<TextBlock>> =
        absorbed.clone().into_iter().map(Some).collect();

    for block in &all {
        let slot = if text.iter().any(|item| item.id == block.id) {
            &mut text_slots[text.iter().position(|item| item.id == block.id).unwrap()]
        } else {
            &mut absorbed_slots[absorbed
                .iter()
                .position(|item| item.id == block.id)
                .unwrap()]
        };

        if !overlaps(&block.rect, &rect) {
            continue;
        }
        if contains(&rect, &block.rect) {
            pieces.push((block.rect, block.text.clone(), block.kind));
            *slot = None;
            merged += 1;
            continue;
        }

        // Partial coverage: split the block at the box.
        let words = block_words(pdf, page, block, vector_words.as_deref())?;
        if words.is_empty() {
            // Nothing to split by: fold the whole block in, so no text is lost
            // and no half-covered block survives with the wrong text.
            pieces.push((block.rect, block.text.clone(), block.kind));
            *slot = None;
            merged += 1;
            continue;
        }
        let (inside, outside): (Vec<Word>, Vec<Word>) = words
            .into_iter()
            .partition(|word| inside(rect, word.rect.centre()));
        inside_words.extend(inside);
        if outside.is_empty() {
            *slot = None;
            merged += 1;
        } else {
            let mut shortened = block.clone();
            shortened.rect = outside
                .iter()
                .fold(outside[0].rect, |union, word| union.union(&word.rect));
            shortened.text = joined(&outside, page.size);
            *slot = Some(shortened);
            split += 1;
        }
    }

    // Text in the box that no block owns.
    let mut free_words = 0usize;
    if let Some(words) = vector_words.as_deref() {
        for word in words {
            if inside(rect, word.rect.centre())
                && all
                    .iter()
                    .all(|block| !inside(block.rect, word.rect.centre()))
            {
                inside_words.push(word.clone());
                free_words += 1;
            }
        }
    }
    // The part of the box no block covers may still hold text: a scan the page
    // OCR missed, or vector text drawn as curves.
    if free_words == 0 && !contains_most(&all, rect) {
        let words = match page.kind {
            PageKind::Vector => rendered_words(pdf, page, rect)?,
            PageKind::Scanned => scanned_words(pdf, page, rect)?,
        };
        inside_words.extend(
            words
                .into_iter()
                .filter(|word| inside(rect, word.rect.centre()))
                .filter(|word| {
                    let centre = word.rect.centre();
                    all.iter().all(|block| !inside(block.rect, centre))
                }),
        );
    }

    if !inside_words.is_empty() {
        for block in textflow::build_blocks(inside_words, page.size) {
            pieces.push((block.rect, block.text, block.kind));
        }
    }

    pieces.sort_by(|a, b| a.0.y0.total_cmp(&b.0.y0).then(a.0.x0.total_cmp(&b.0.x0)));

    let empty = pieces.is_empty();
    let (group_rect, group_text, group_kind) = if empty {
        (rect, String::new(), BlockKind::Prose)
    } else {
        let group_rect = pieces
            .iter()
            .fold(pieces[0].0, |union, piece| union.union(&piece.0));
        let group_text = pieces
            .iter()
            .map(|piece| piece.1.trim())
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let first_kind = pieces[0].2;
        let group_kind = if pieces.iter().all(|piece| piece.2 == first_kind) {
            first_kind
        } else {
            BlockKind::Prose
        };
        (group_rect, group_text, group_kind)
    };

    let mut kept_text: Vec<TextBlock> = text_slots.into_iter().flatten().collect();
    let kept_absorbed: Vec<TextBlock> = absorbed_slots.into_iter().flatten().collect();
    kept_text.push(TextBlock {
        id: next_id,
        rect: group_rect,
        text: group_text,
        kind: group_kind,
        translation: None,
    });
    page.text = kept_text;
    page.absorbed = kept_absorbed;
    textflow::reabsorb_for(page, book);
    textflow::prune_flow(page);

    let in_text = page.text.iter().any(|block| block.id == next_id);
    Ok(Group {
        first: in_text.then_some(next_id),
        absorbed: usize::from(!in_text && page.absorbed.iter().any(|block| block.id == next_id)),
        merged,
        split,
        empty,
    })
}

/// The words that belong to one block: the PDF's on a vector page, a deep OCR
/// pass over the block's area on a scan.
fn block_words(
    pdf: &PdfDoc,
    page: &Page,
    block: &TextBlock,
    vector_words: Option<&[Word]>,
) -> Result<Vec<Word>> {
    match vector_words {
        Some(words) => Ok(words
            .iter()
            .filter(|word| inside(block.rect, word.rect.centre()))
            .cloned()
            .collect()),
        None => scanned_words(pdf, page, block.rect),
    }
}

fn joined(words: &[Word], size: (f32, f32)) -> String {
    textflow::build_blocks(words.to_vec(), size)
        .iter()
        .map(|block| block.text.trim())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn overlaps(a: &Rect, b: &Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}

fn contains(outer: &Rect, inner: &Rect) -> bool {
    outer.x0 <= inner.x0 && outer.y0 <= inner.y0 && outer.x1 >= inner.x1 && outer.y1 >= inner.y1
}

/// Whether the box is (almost) all covered by blocks, so a scan has no free
/// area worth another OCR pass.
fn contains_most(blocks: &[TextBlock], rect: Rect) -> bool {
    let area = rect.area();
    if area <= 0.0 {
        return true;
    }
    let covered: f32 = blocks
        .iter()
        .map(|block| {
            let width = block.rect.x1.min(rect.x1) - block.rect.x0.max(rect.x0);
            let height = block.rect.y1.min(rect.y1) - block.rect.y0.max(rect.y0);
            (width.max(0.0) * height.max(0.0)).min(area)
        })
        .sum();
    covered / area >= 0.95
}

/// Deep OCR of a scanned box: the same deskewed, margin-masked raster detection
/// uses, cropped and doubled, then two segmentation passes.
fn scanned_words(pdf: &PdfDoc, page: &Page, rect: Rect) -> Result<Vec<Word>> {
    let index = page.index as usize;
    let dpi = scan::image_dpi(pdf, index)?;
    let mut raster = scan::deskewed_raster(pdf, index, dpi, page.skew_deg)?;
    scan::mask_margins(&mut raster);
    let Some(crop) = crop_upscaled(&raster, rect) else {
        return Ok(Vec::new());
    };
    best_pass(&crop.raster, crop.origin)
}

/// OCR of the rectangle rendered from the PDF, for text with no text layer.
fn rendered_words(pdf: &PdfDoc, page: &Page, rect: Rect) -> Result<Vec<Word>> {
    let width_px = (rect.width() * VECTOR_OCR_DPI / 72.0).round().max(1.0) as u32;
    let gray = render::render_region(
        pdf,
        page.index as usize,
        rect,
        0.0,
        width_px,
        VECTOR_OCR_DPI,
    )?;
    let raster = Raster {
        width: gray.width,
        height: gray.height,
        data: gray.data,
        dpi: VECTOR_OCR_DPI,
        scale: VECTOR_OCR_DPI / 72.0,
        ink_threshold: VECTOR_INK_THRESHOLD,
    };
    best_pass(&raster, (rect.x0, rect.y0))
}

/// Runs the two segmentation modes and keeps the pass that recognises more
/// characters; psm 6 wins a tie because a box is usually one uniform block.
/// Word rectangles are shifted from the crop to page points.
fn best_pass(raster: &Raster, origin: (f32, f32)) -> Result<Vec<Word>> {
    let mut best: Vec<Word> = Vec::new();
    for psm in [6u8, 3u8] {
        let words = ocr::words_with(raster, "spa", Some(psm), BOX_CONFIDENCE)?;
        if characters(&words) > characters(&best) {
            best = words;
        }
    }
    for word in &mut best {
        word.rect = Rect::new(
            word.rect.x0 + origin.0,
            word.rect.y0 + origin.1,
            word.rect.x1 + origin.0,
            word.rect.y1 + origin.1,
        );
    }
    Ok(best)
}

fn characters(words: &[Word]) -> usize {
    words.iter().map(|word| word.text.chars().count()).sum()
}

/// Crops the raster to `rect` and doubles it with a triangle filter, because
/// Tesseract does better on text it sees at twice the size.
pub fn crop_upscaled(raster: &Raster, rect: Rect) -> Option<Crop> {
    let (x0, y0, x1, y1) = raster.pixel_bounds(rect);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let width = x1 - x0;
    let height = y1 - y0;
    let mut data = Vec::with_capacity((width * height) as usize);
    for row in 0..height {
        let start = ((y0 + row) * raster.width + x0) as usize;
        data.extend_from_slice(&raster.data[start..start + width as usize]);
    }

    let source = GrayImage::from_raw(width, height, data)?;
    let upscaled = resize(&source, width * 2, height * 2, FilterType::Triangle);
    Some(Crop {
        raster: Raster {
            width: width * 2,
            height: height * 2,
            data: upscaled.into_raw(),
            dpi: raster.dpi * 2.0,
            scale: raster.scale * 2.0,
            ink_threshold: raster.ink_threshold,
        },
        origin: (x0 as f32 / raster.scale, y0 as f32 / raster.scale),
    })
}

fn validate_rect(page: &Page, rect: Rect) -> Result<()> {
    if !rect.x0.is_finite() || !rect.y0.is_finite() || !rect.x1.is_finite() || !rect.y1.is_finite()
    {
        bail!("the box is not a rectangle");
    }
    if rect.width() < MIN_BOX_PT || rect.height() < MIN_BOX_PT {
        bail!("the box is too small: it needs at least {MIN_BOX_PT:.0} pt on each side");
    }
    if rect.x0 < 0.0 || rect.y0 < 0.0 || rect.x1 > page.size.0 || rect.y1 > page.size.1 {
        bail!("the box is outside the page");
    }
    Ok(())
}

fn inside(rect: Rect, (x, y): (f32, f32)) -> bool {
    x >= rect.x0 && x <= rect.x1 && y >= rect.y0 && y <= rect.y1
}
