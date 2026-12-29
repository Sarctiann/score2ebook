//! Findings: pages that need a human decision.
//!
//! Detection records *why* a page looks wrong or incomplete; the editor turns
//! the list into a review queue. Findings are page-level on purpose: the user
//! decides in context what the figure or the missing text is.

use crate::model::{BlockKind, Finding, FindingKind, Page, PageKind, PageLayout, Rect, TextBlock};
use crate::ocr;
use crate::pdf::{DrawingGroup, ImageRect, Word};
use crate::raster::Raster;

/// Thresholds for treating a PDF source as a possible figure.
#[derive(Debug, Clone, Copy)]
pub struct FigureThresholds {
    pub min_area_fraction: f32,
    pub min_height_fraction: f32,
    pub min_aspect: f32,
    pub max_aspect: f32,
    pub cluster_gap_pt: f32,
    pub min_drawing_items: usize,
    pub max_score_overlap: f32,
    pub max_text_chars: usize,
}

impl Default for FigureThresholds {
    fn default() -> Self {
        Self {
            min_area_fraction: 0.04,
            min_height_fraction: 0.15,
            min_aspect: 0.25,
            max_aspect: 4.0,
            cluster_gap_pt: 12.0,
            min_drawing_items: 3,
            max_score_overlap: 0.50,
            max_text_chars: 200,
        }
    }
}

#[derive(Clone, Copy)]
struct Candidate {
    rect: Rect,
    items: usize,
    drawing: bool,
}

/// A figure candidate that passed the shared geometry thresholds. Page-level
/// guards (score overlap, text length, and book-only rules) are applied by the
/// caller that owns the page context.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FigureCandidate {
    pub rect: Rect,
    pub drawing: bool,
}

fn build_candidates(
    images: &[ImageRect],
    drawings: &[DrawingGroup],
    thresholds: &FigureThresholds,
) -> Vec<Candidate> {
    let mut candidates: Vec<Candidate> = images
        .iter()
        .map(|image| Candidate {
            rect: image.rect,
            items: 0,
            drawing: false,
        })
        .collect();
    candidates.extend(drawing_clusters(drawings, thresholds.cluster_gap_pt));
    candidates
}

/// Shared vector figure candidates: embedded image placements and drawing
/// clusters that pass the geometric thresholds, before page-specific text or
/// score guards.
pub fn figure_candidates(
    page_size: (f32, f32),
    images: &[ImageRect],
    drawings: &[DrawingGroup],
) -> Vec<FigureCandidate> {
    let thresholds = FigureThresholds::default();
    build_candidates(images, drawings, &thresholds)
        .into_iter()
        .filter(|candidate| geometry_ok(*candidate, page_size, &thresholds))
        .map(|candidate| FigureCandidate {
            rect: candidate.rect,
            drawing: candidate.drawing,
        })
        .collect()
}

/// Record one `PossibleFigure` finding when an image placement or a drawing
/// cluster looks like a photo or a diagram.
pub fn attach_figure(
    page: &mut Page,
    page_size: (f32, f32),
    images: &[ImageRect],
    drawings: &[DrawingGroup],
) {
    let thresholds = FigureThresholds::default();
    let candidates = build_candidates(images, drawings, &thresholds);

    let count = candidates
        .iter()
        .filter(|candidate| {
            geometry_ok(**candidate, page_size, &thresholds)
                && page_guards_ok(candidate.rect, page, &thresholds)
        })
        .count();

    if count > 0 {
        page.findings.push(Finding {
            kind: FindingKind::PossibleFigure,
            detail: format!("{count} figure candidate(s)"),
        });
    }
}

fn drawing_clusters(drawings: &[DrawingGroup], gap: f32) -> Vec<Candidate> {
    let mut merged: Vec<(Rect, usize)> = drawings
        .iter()
        .map(|drawing| (drawing.rect, drawing.items))
        .collect();

    loop {
        let mut changed = false;
        let mut next: Vec<(Rect, usize)> = Vec::with_capacity(merged.len());
        'outer: while let Some((rect, items)) = merged.pop() {
            for other in &mut merged {
                if near(rect, other.0, gap) {
                    other.0 = other.0.union(&rect);
                    other.1 += items;
                    changed = true;
                    continue 'outer;
                }
            }
            next.push((rect, items));
        }
        merged = next;
        if !changed {
            break;
        }
    }

    merged
        .into_iter()
        .map(|(rect, items)| Candidate {
            rect,
            items,
            drawing: true,
        })
        .collect()
}

fn near(a: Rect, b: Rect, gap: f32) -> bool {
    a.x1 + gap >= b.x0 && b.x1 + gap >= a.x0 && a.y1 + gap >= b.y0 && b.y1 + gap >= a.y0
}

fn geometry_ok(candidate: Candidate, page_size: (f32, f32), thresholds: &FigureThresholds) -> bool {
    let rect = candidate.rect;
    let (page_width, page_height) = page_size;
    if rect.area() < page_width * page_height * thresholds.min_area_fraction {
        return false;
    }
    if rect.height() < page_height * thresholds.min_height_fraction {
        return false;
    }
    let aspect = rect.width() / rect.height().max(f32::EPSILON);
    if !(thresholds.min_aspect..=thresholds.max_aspect).contains(&aspect) {
        return false;
    }
    !(candidate.drawing && candidate.items < thresholds.min_drawing_items)
}

fn page_guards_ok(rect: Rect, page: &Page, thresholds: &FigureThresholds) -> bool {
    if score_overlap(rect, page) > thresholds.max_score_overlap {
        return false;
    }

    let text_chars: usize = page
        .text
        .iter()
        .chain(page.absorbed.iter())
        .filter(|block| centre_inside(rect, block.rect))
        .map(|block| block.text.chars().count())
        .sum();
    text_chars <= thresholds.max_text_chars
}

fn score_overlap(rect: Rect, page: &Page) -> f32 {
    if rect.area() <= 0.0 {
        return 0.0;
    }
    let mut covered = 0.0;
    for region in &page.regions {
        let width = rect.x1.min(region.rect.x1) - rect.x0.max(region.rect.x0);
        let height = rect.y1.min(region.rect.y1) - rect.y0.max(region.rect.y0);
        if width > 0.0 && height > 0.0 {
            covered += width * height;
        }
    }
    (covered / rect.area()).min(1.0)
}

fn centre_inside(outer: Rect, inner: Rect) -> bool {
    let (cx, cy) = inner.centre();
    cx >= outer.x0 && cx <= outer.x1 && cy >= outer.y0 && cy <= outer.y1
}

/// Re-reads the standalone drop-cap letters from the page. The inline OCR of a
/// decorated initial is unreliable (`L` comes back as `I`); the glyph on its own
/// is what `single_character` reads well. Leaves the word alone when OCR returns
/// nothing, so a page without a readable glyph keeps the inline text.
pub fn repair_drop_cap_words(words: &mut [Word], raster: &Raster) {
    let mut heights: Vec<f32> = words
        .iter()
        .filter(|word| word.text.chars().count() >= 2)
        .map(|word| word.rect.height())
        .collect();
    if heights.is_empty() {
        return;
    }
    heights.sort_by(f32::total_cmp);
    let median = heights[heights.len() / 2];
    if median <= 0.0 {
        return;
    }

    let components = ink_components(raster);
    for word in words {
        let single = word.text.chars().count() == 1
            && word
                .text
                .chars()
                .next()
                .is_some_and(|ch| ch.is_alphabetic());
        if !single || word.rect.height() < median * 2.5 || word.rect.height() < 20.0 {
            continue;
        }
        // Tesseract's word box can clip the foot of a decorated cap, which turns
        // an `L` into an `I`. The ink component is the whole glyph.
        let glyph = glyph_around(&components, word.rect).unwrap_or(word.rect);
        if let Ok(Some(letter)) = ocr::single_character(raster, glyph.expand(1.0, 1.0)) {
            word.text = letter.to_string();
        }
    }
}

fn glyph_around(components: &[Rect], word: Rect) -> Option<Rect> {
    components
        .iter()
        .copied()
        .max_by(|a, b| intersection_area(*a, word).total_cmp(&intersection_area(*b, word)))
        .filter(|component| intersection_area(*component, word) > 0.0)
}

fn intersection_area(a: Rect, b: Rect) -> f32 {
    let width = (a.x1.min(b.x1) - a.x0.max(b.x0)).max(0.0);
    let height = (a.y1.min(b.y1) - a.y0.max(b.y0)).max(0.0);
    width * height
}

/// Recognises the drop caps that Tesseract skipped and puts the letter back in
/// front of the paragraph. The cap is a separate large glyph, so it is cropped
/// and read on its own.
pub fn repair_drop_caps(blocks: &mut [TextBlock], raster: &Raster) {
    let components = ink_components(raster);

    for block in blocks {
        if !starts_lowercase_prose(block) {
            continue;
        }

        let inside: Vec<Rect> = components
            .iter()
            .filter(|component| centre_inside(block.rect, **component))
            .copied()
            .collect();
        if inside.len() < 5 {
            continue;
        }

        let mut heights: Vec<f32> = inside.iter().map(Rect::height).collect();
        heights.sort_by(f32::total_cmp);
        let h = heights[heights.len() / 2];
        if h <= 0.0 {
            continue;
        }
        let first_y = inside
            .iter()
            .map(|rect| rect.y0)
            .fold(f32::INFINITY, f32::min);

        let starts_punctuation = block
            .text
            .trim_start()
            .chars()
            .next()
            .is_some_and(|ch| !ch.is_alphanumeric());
        let glyph = if starts_punctuation {
            drop_cap_glyph_at_start(&components, block, first_y, h)
                .or_else(|| drop_cap_glyph(&components, block, first_y, h))
        } else {
            drop_cap_glyph(&components, block, first_y, h)
        };
        let Some(glyph) = glyph else {
            continue;
        };
        // A glyph much taller than a real cap is a staff ornament or a photo
        // edge; reading it would insert a random letter.
        if glyph.height() > 60.0 {
            continue;
        }
        if let Ok(Some(letter)) = ocr::single_character(raster, glyph.expand(1.0, 1.0)) {
            let text = block
                .text
                .trim_start()
                .trim_start_matches(|ch: char| !ch.is_alphanumeric());
            block.text = format!("{letter}{text}");
        }
    }
}

fn drop_cap_glyph(components: &[Rect], block: &TextBlock, first_y: f32, h: f32) -> Option<Rect> {
    components.iter().copied().find(|component| {
        component.height() >= 12.0
            && component.y0 <= first_y + h
            && component.y1 >= first_y + h
            && component.x1 <= block.rect.x0 + 0.1 * h
            && component.x1 >= block.rect.x0 - 3.0 * h
            && component.width() <= 8.0 * h
            && component.height() >= 3.0 * h
    })
}

/// The OCR sometimes puts the cap itself at the block start as punctuation
/// (`] os acordes`). The glyph is then inside the block's left edge, not left
/// of it.
fn drop_cap_glyph_at_start(
    components: &[Rect],
    block: &TextBlock,
    first_y: f32,
    h: f32,
) -> Option<Rect> {
    components.iter().copied().find(|component| {
        component.height() >= 12.0
            && component.y0 <= first_y + h
            && component.y1 >= first_y + h
            && component.x0 >= block.rect.x0 - 1.0
            && component.x1 <= block.rect.x0 + 4.0 * h
            && component.width() <= 8.0 * h
            && component.height() >= 3.0 * h
    })
}

/// Flag a prose block that starts lowercase while a taller glyph sits flush
/// to its left: the drop cap that OCR skipped.
pub fn attach_drop_cap(page: &mut Page, raster: &Raster) {
    if !page.text.iter().any(starts_lowercase_prose) {
        return;
    }

    let components = ink_components(raster);

    for block in &page.text {
        if !starts_lowercase_prose(block) {
            continue;
        }
        // One page-level finding is enough; the editor reviews the page once.
        if page
            .findings
            .iter()
            .any(|finding| finding.kind == FindingKind::MissingDropCap)
        {
            break;
        }

        let inside: Vec<Rect> = components
            .iter()
            .filter(|component| centre_inside(block.rect, **component))
            .copied()
            .collect();
        if inside.len() < 5 {
            continue;
        }

        let mut heights: Vec<f32> = inside.iter().map(Rect::height).collect();
        heights.sort_by(f32::total_cmp);
        let h = heights[heights.len() / 2];
        if h <= 0.0 {
            continue;
        }

        let first_y = inside
            .iter()
            .map(|rect| rect.y0)
            .fold(f32::INFINITY, f32::min);
        let glyph = drop_cap_glyph(&components, block, first_y, h);

        if let Some(glyph) = glyph {
            page.findings.push(Finding {
                kind: FindingKind::MissingDropCap,
                detail: format!("possible drop cap, {:.0} pt tall", glyph.height()),
            });
        } else if let Some(height) = tall_ink_at_left(raster, block.rect, first_y, h) {
            if height < 12.0 {
                continue;
            }
            // The drop cap can touch the first line or the page frame, so its
            // ink component is not a compact glyph box. Look for a tall ink
            // column in the narrow band left of the text instead.
            page.findings.push(Finding {
                kind: FindingKind::MissingDropCap,
                detail: format!("possible drop cap, {height:.0} pt tall"),
            });
        }
    }
}

/// Longest vertical ink run in a narrow band just left of `block`, over the
/// first few lines. `h` is the local x-height proxy: a drop cap spans at least
/// three of them, an ordinary ascender does not.
fn tall_ink_at_left(raster: &Raster, block: Rect, first_y: f32, h: f32) -> Option<f32> {
    if h <= 0.0 || raster.scale <= 0.0 {
        return None;
    }

    let scale = raster.scale;
    let x0 = ((block.x0 - 4.0 * h) * scale).floor().max(0.0) as u32;
    let x1 = (block.x0 * scale).ceil().min(raster.width as f32) as u32;
    let y0 = (first_y * scale).floor().max(0.0) as u32;
    let y1 = ((first_y + 4.0 * h) * scale)
        .ceil()
        .min(raster.height as f32) as u32;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }

    let min_run = (3.0 * h * scale).ceil() as u32;
    let mut longest = 0;
    let mut best: Option<(u32, u32, u32)> = None;
    for x in x0..x1 {
        let mut run = 0;
        let mut start = 0;
        for y in y0..y1 {
            if raster.is_ink(x, y) {
                if run == 0 {
                    start = y;
                }
                run += 1;
                if run > longest {
                    longest = run;
                    best = Some((x, start, y));
                }
            } else {
                run = 0;
            }
        }
    }

    let (x, mut top, mut bottom) = best?;
    if longest < min_run {
        return None;
    }

    // Report the whole glyph, not just the part inside the first-lines window.
    while top > 0 && raster.is_ink(x, top - 1) {
        top -= 1;
    }
    while bottom + 1 < raster.height && raster.is_ink(x, bottom + 1) {
        bottom += 1;
    }

    Some((bottom + 1 - top) as f32 / scale)
}

fn starts_lowercase_prose(block: &crate::model::TextBlock) -> bool {
    block.kind == BlockKind::Prose
        && block
            .text
            .trim_start()
            .chars()
            .find(|ch| ch.is_alphabetic())
            .is_some_and(|ch| ch.is_lowercase())
}

/// 4-neighbour connected components of ink, in page points.
fn ink_components(raster: &Raster) -> Vec<Rect> {
    let width = raster.width as usize;
    let height = raster.height as usize;
    let mut seen = vec![false; width * height];
    let mut components = Vec::new();

    for y in 0..height {
        for x in 0..width {
            let index = y * width + x;
            if seen[index] || !raster.is_ink(x as u32, y as u32) {
                continue;
            }

            seen[index] = true;
            let mut stack = vec![(x, y)];
            let (mut min_x, mut min_y, mut max_x, mut max_y) = (x, y, x, y);

            while let Some((cx, cy)) = stack.pop() {
                min_x = min_x.min(cx);
                min_y = min_y.min(cy);
                max_x = max_x.max(cx);
                max_y = max_y.max(cy);

                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                    let nx = cx as i32 + dx;
                    let ny = cy as i32 + dy;
                    if nx < 0 || ny < 0 || nx >= width as i32 || ny >= height as i32 {
                        continue;
                    }
                    let next = ny as usize * width + nx as usize;
                    if !seen[next] && raster.is_ink(nx as u32, ny as u32) {
                        seen[next] = true;
                        stack.push((nx as usize, ny as usize));
                    }
                }
            }

            components.push(Rect::new(
                min_x as f32 / raster.scale,
                min_y as f32 / raster.scale,
                (max_x + 1) as f32 / raster.scale,
                (max_y + 1) as f32 / raster.scale,
            ));
        }
    }

    components
}

/// How much a page needs attention, for ordering the review queue.
///
/// 3 — content may be missing from the book: systems with no crop, an image
/// page that produced nothing, a notation label outside every crop, text in the
/// wrong order.
/// 2 — a crop boundary may hide or clip text.
/// 1 — something to look at, but the book still holds the content.
pub fn severity(kind: FindingKind) -> u8 {
    match kind {
        FindingKind::ZeroRegions
        | FindingKind::PageImageDropped
        | FindingKind::NotationOutsideRegion
        | FindingKind::ScrambledReadingOrder
        | FindingKind::IllegibleText => 3,
        FindingKind::TextInsideRegion
        | FindingKind::RegionClipsBlock
        | FindingKind::RegionAspectOutlier => 2,
        FindingKind::PossibleFigure | FindingKind::AngleSpread | FindingKind::MissingDropCap => 1,
    }
}

/// The severity of a page: its worst finding, or zero when it has none.
pub fn page_severity(page: &Page) -> u8 {
    page.findings
        .iter()
        .map(|finding| severity(finding.kind))
        .max()
        .unwrap_or(0)
}

/// What the page holds: one image, text only, or text plus score.
pub fn layout(page: &Page) -> PageLayout {
    if page.text.is_empty() {
        PageLayout::Image
    } else if page.regions.is_empty() {
        PageLayout::Text
    } else {
        PageLayout::Mixed
    }
}

/// Append the geometry invariants that used to live in the report.
///
/// One finding per page and kind.
pub fn attach_invariants(pages: &mut [Page]) {
    for page in pages {
        if page.regions.is_empty() && !page.systems.is_empty() {
            page.findings.push(Finding {
                kind: FindingKind::ZeroRegions,
                detail: format!("{} systems but no regions", page.systems.len()),
            });
        }

        if let Some(system) = page
            .systems
            .iter()
            .find(|system| system.angle_deg.abs() > 1.0)
        {
            page.findings.push(Finding {
                kind: FindingKind::AngleSpread,
                detail: format!("system angle {:.2}°", system.angle_deg),
            });
        }

        let mut text_inside = false;
        let mut clips_block = false;

        for region in &page.regions {
            for block in &page.text {
                if !overlaps_area(&region.rect, &block.rect) {
                    continue;
                }

                let (cx, cy) = block.rect.centre();
                let centre_inside = cx >= region.rect.x0
                    && cx <= region.rect.x1
                    && cy >= region.rect.y0
                    && cy <= region.rect.y1;

                if centre_inside {
                    if !text_inside {
                        text_inside = true;
                        page.findings.push(Finding {
                            kind: FindingKind::TextInsideRegion,
                            detail: format!("region {} contains surviving text", region.id),
                        });
                    }
                } else if !clips_block {
                    clips_block = true;
                    page.findings.push(Finding {
                        kind: FindingKind::RegionClipsBlock,
                        detail: format!("region {} cuts through surviving text", region.id),
                    });
                }
            }
        }

        for region in &page.regions {
            if region.kind != crate::model::RegionKind::Score {
                continue;
            }
            let ratio = if region.rect.width() > 0.0 {
                region.rect.height() / region.rect.width()
            } else {
                0.0
            };
            // A single-staff example with a chord line above and lyrics below
            // is legitimately taller than it is wide; a table is wide.
            if !(0.03..=1.20).contains(&ratio) {
                page.findings.push(Finding {
                    kind: FindingKind::RegionAspectOutlier,
                    detail: format!("region {} ratio {ratio:.3}", region.id),
                });
            }
        }

        attach_visibility(page);
        attach_illegible(page);
    }
}

/// Smallest share of unreadable characters that makes a block unreadable.
const UNREADABLE_SHARE: f32 = 0.5;
/// Shorter blocks are too small to judge: one glyph says nothing.
const MIN_BLOCK_CHARS: usize = 3;
/// A scanned page with less readable text than this is treated as OCR failure:
/// one character per 50,000 pt², about ten on an A4 page.
const MIN_SCANNED_TEXT_DENSITY: f32 = 1.0 / 50_000.0;

/// Characters the book cannot carry as text: private-use glyphs (the music
/// font's own encoding), the replacement character an OCR uses when it cannot
/// map a glyph, the object replacement character, and stray control codes.
fn unreadable(ch: char) -> bool {
    matches!(ch, '\u{fffd}' | '\u{fffc}')
        || ('\u{e000}'..='\u{f8ff}').contains(&ch)
        || ('\u{f0000}'..='\u{ffffd}').contains(&ch)
        || ('\u{100000}'..='\u{10fffd}').contains(&ch)
        || (ch.is_control() && !ch.is_whitespace())
}

/// Flags text that cannot be read: a block mostly of unreadable characters, or
/// a scanned page whose OCR found next to nothing. One finding per page.
fn attach_illegible(page: &mut Page) {
    if page
        .findings
        .iter()
        .any(|finding| finding.kind == FindingKind::IllegibleText)
    {
        return;
    }

    let blocks: Vec<&TextBlock> = page.text.iter().chain(page.absorbed.iter()).collect();
    let mut total = 0usize;
    let mut bad = 0usize;
    let mut bad_blocks = 0usize;
    for block in &blocks {
        let chars: Vec<char> = block
            .text
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect();
        let unreadable_chars = chars.iter().filter(|ch| unreadable(**ch)).count();
        total += chars.len();
        bad += unreadable_chars;
        if chars.len() >= MIN_BLOCK_CHARS
            && unreadable_chars as f32 / chars.len() as f32 >= UNREADABLE_SHARE
        {
            bad_blocks += 1;
        }
    }

    if bad_blocks > 0 && total > 0 {
        let share = bad as f32 / total as f32;
        page.findings.push(Finding {
            kind: FindingKind::IllegibleText,
            detail: format!(
                "{:.0}% of the text is private-use or unmapped ({} block{})",
                share * 100.0,
                bad_blocks,
                if bad_blocks == 1 { "" } else { "s" }
            ),
        });
        return;
    }

    // A scanned page that holds nothing but images has no text to read: a blank
    // leaf is blank, a photo is a photo, and `PageImageDropped` already flags the
    // image page that produced no crop at all.
    let image_only = page.text.is_empty()
        && page.absorbed.is_empty()
        && (page.regions.is_empty() || is_one_image(page));
    if page.kind != PageKind::Scanned || image_only {
        return;
    }
    let area = page.size.0 * page.size.1;
    let readable = total.saturating_sub(bad);
    let density = if area > 0.0 {
        readable as f32 / area
    } else {
        f32::INFINITY
    };
    if readable == 0 {
        page.findings.push(Finding {
            kind: FindingKind::IllegibleText,
            detail: "no readable text on the page".to_owned(),
        });
    } else if density < MIN_SCANNED_TEXT_DENSITY {
        page.findings.push(Finding {
            kind: FindingKind::IllegibleText,
            detail: format!(
                "only {readable} readable character{} on the page",
                if readable == 1 { "" } else { "s" }
            ),
        });
    }
}

/// Whether the page holds one image and nothing else: the shape a scanned page
/// gets when it is a photo or a shaded table rather than text.
fn is_one_image(page: &Page) -> bool {
    page.text.is_empty()
        && page.absorbed.is_empty()
        && page.regions.len() == 1
        && page.regions[0].kind == crate::model::RegionKind::Figure
        && page.regions[0].rect.width() >= page.size.0 * 0.9
        && page.regions[0].rect.height() >= page.size.1 * 0.9
}

/// Failures that do not break a region invariant but leave content invisible:
/// an image page with no region, a notation label outside every crop, or text
/// that jumped back to an earlier column.
fn attach_visibility(page: &mut Page) {
    if page.index > 0
        && page.text.is_empty()
        && page.regions.is_empty()
        && (page.kind == PageKind::Scanned
            || page
                .findings
                .iter()
                .any(|finding| finding.kind == FindingKind::PossibleFigure))
    {
        page.findings.push(Finding {
            kind: FindingKind::PageImageDropped,
            detail: "image page produced no region".to_owned(),
        });
    }

    if !page.regions.is_empty() {
        let labels: Vec<&TextBlock> = page
            .text
            .iter()
            .filter(|block| matches!(block.kind, BlockKind::Prose | BlockKind::Note))
            .filter(|block| {
                !page
                    .regions
                    .iter()
                    .any(|region| region.rect.intersects(&block.rect))
            })
            .filter(|block| is_notation_label(&block.text))
            .collect();
        if !labels.is_empty() {
            page.findings.push(Finding {
                kind: FindingKind::NotationOutsideRegion,
                detail: format!(
                    "{} notation label(s) outside every region, first {:?}",
                    labels.len(),
                    labels[0].text.trim()
                ),
            });
        }
    }

    if reading_order_scrambled(page) {
        page.findings.push(Finding {
            kind: FindingKind::ScrambledReadingOrder,
            detail: "text order returns to an earlier column or line".to_owned(),
        });
    }
}

fn is_notation_label(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 24 {
        return false;
    }
    text.split_whitespace()
        .all(|token| is_chord_token(token.trim_matches(['.', ',', ';'])))
}

fn is_chord_token(token: &str) -> bool {
    let mut chars = token.chars();
    let Some(root) = chars.next() else {
        return false;
    };
    if !('A'..='G').contains(&root) {
        return false;
    }
    let rest: String = chars.collect();
    let Some(first) = rest.chars().next() else {
        return false;
    };
    let lower = rest.to_lowercase();
    first.is_ascii_digit()
        || "#bΔ°ø+-/".contains(first)
        || ["maj", "min", "dim", "aug", "sus", "add", "alt", "m"]
            .iter()
            .any(|prefix| lower.starts_with(prefix))
}

fn reading_order_scrambled(page: &Page) -> bool {
    if page.columns.len() < 2 {
        return false;
    }

    let mut max_column = 0usize;
    let mut last_y: Vec<Option<f32>> = vec![None; page.columns.len()];

    for block in &page.text {
        if matches!(
            block.kind,
            BlockKind::Caption | BlockKind::Footnote | BlockKind::RunningHeader
        ) {
            continue;
        }
        let (centre_x, _) = block.rect.centre();
        let Some(column) = page
            .columns
            .iter()
            .position(|candidate| centre_x >= candidate.x0 && centre_x <= candidate.x1)
        else {
            continue;
        };
        let bounds = page.columns[column];
        // A full-width heading is not part of either column.
        if block.rect.x0 < bounds.x0 - 1.0 || block.rect.x1 > bounds.x1 + 1.0 {
            continue;
        }
        if column < max_column {
            return true;
        }
        if let Some(previous) = last_y[column] {
            if block.rect.y0 + 1.0 < previous {
                return true;
            }
        }
        last_y[column] = Some(block.rect.y0);
        max_column = max_column.max(column);
    }

    false
}

/// Area overlap. Shared borders count as clear: a crop that ends where a line
/// starts does not cut it.
fn overlaps_area(a: &crate::model::Rect, b: &crate::model::Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}
