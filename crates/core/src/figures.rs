//! Conservative figure detection for scanned pages.
//!
//! Scans do not expose image placements or vector drawing groups. This pass
//! masks text and score regions, then looks for large, dense ink clusters that
//! remain. It is deliberately structural and deterministic.

use crate::model::{BlockKind, Rect, Region, RegionKind, RegionSource, TextBlock};
use crate::pdf::{DrawingGroup, ImageRect};
use crate::raster::Raster;
use crate::review::{figure_candidates, FigureThresholds};

#[derive(Debug, Clone, Copy)]
struct Thresholds {
    cell_px: u32,
    mask_margin_pt: f32,
    merge_gap_pt: f32,
    min_width_fraction: f32,
    min_height_fraction: f32,
    min_area_fraction: f32,
    min_density: f32,
    max_score_overlap: f32,
    max_text_coverage: f32,
    pad_pt: f32,
    label_margin_pt: f32,
    label_max_chars: usize,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            cell_px: 4,
            mask_margin_pt: 2.0,
            merge_gap_pt: 12.0,
            min_width_fraction: 0.18,
            min_height_fraction: 0.15,
            min_area_fraction: 0.04,
            min_density: 0.02,
            max_score_overlap: 0.50,
            max_text_coverage: 0.20,
            pad_pt: 3.0,
            label_margin_pt: 12.0,
            label_max_chars: 6,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Component {
    rect: Rect,
    cells: usize,
}

/// Detects high-confidence photo and diagram regions on a scanned page.
///
/// Existing score regions and every text block are masked before clustering, so
/// prose and staves cannot become figures. Short labels near a sparse cluster are
/// included in its rectangle so they are absorbed with the image.
pub fn detect_scanned_figures(
    raster: &Raster,
    page_size: (f32, f32),
    text: &[TextBlock],
    score_regions: &[Region],
    first_id: u32,
) -> Vec<Region> {
    let thresholds = Thresholds::default();
    let components = ink_components(raster, text, score_regions, thresholds);
    let merged = merge_components(components, thresholds.merge_gap_pt);
    let page_area = page_size.0 * page_size.1;

    let mut candidates = merged
        .into_iter()
        .filter(|component| {
            let width_fraction = component.rect.width() / page_size.0;
            let height_fraction = component.rect.height() / page_size.1;
            let area_fraction = component.rect.area() / page_area;
            let grid_width = (component.rect.width() * raster.scale / thresholds.cell_px as f32)
                .ceil()
                .max(1.0) as usize;
            let grid_height = (component.rect.height() * raster.scale / thresholds.cell_px as f32)
                .ceil()
                .max(1.0) as usize;
            let density = component.cells as f32 / (grid_width * grid_height) as f32;
            width_fraction >= thresholds.min_width_fraction
                && height_fraction >= thresholds.min_height_fraction
                && area_fraction >= thresholds.min_area_fraction
                && density >= thresholds.min_density
                && score_overlap(component.rect, score_regions) <= thresholds.max_score_overlap
        })
        .collect::<Vec<_>>();

    candidates.sort_by(|a, b| {
        a.rect
            .y0
            .partial_cmp(&b.rect.y0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                a.rect
                    .x0
                    .partial_cmp(&b.rect.x0)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });

    let mut regions = Vec::new();
    for component in candidates {
        let density = component_density(component, raster.scale, thresholds.cell_px);
        let mut rect = component
            .rect
            .expand(thresholds.pad_pt, thresholds.pad_pt)
            .clamp(page_size.0, page_size.1);
        for block in text {
            let (cx, cy) = block.rect.centre();
            if point_inside(cx, cy, rect) {
                rect = rect.union(&block.rect);
            }
        }
        if density < 0.15 {
            let label_zone = rect.expand(thresholds.label_margin_pt, thresholds.label_margin_pt);
            for block in text {
                if block.text.chars().count() <= thresholds.label_max_chars
                    && label_zone.intersects(&block.rect)
                {
                    rect = rect.union(&block.rect);
                }
            }
        }
        let rect = rect.clamp(page_size.0, page_size.1);
        if text_coverage(rect, text) > thresholds.max_text_coverage {
            continue;
        }
        regions.push(Region {
            id: first_id + regions.len() as u32,
            kind: RegionKind::Figure,
            rect,
            system_ids: Vec::new(),
            caption: None,
            source: RegionSource::Auto,
            angle_deg: None,
            math: None,
        });
    }
    regions
}

/// Detects book figures with shared candidate extraction and book-specific
/// guards. Accepted candidates become `Figure` regions; rejected candidates are
/// returned separately by the detailed pipeline variant so they can stay in the
/// review queue with a reason.
pub fn detect_book_figures(
    raster: &Raster,
    page_size: (f32, f32),
    blocks: &[TextBlock],
    images: &[ImageRect],
    drawings: &[DrawingGroup],
    scanned: bool,
    first_id: u32,
) -> Vec<Region> {
    detect_book_figures_detailed(
        raster, page_size, blocks, images, drawings, scanned, first_id,
    )
    .0
}

pub(crate) fn detect_book_figures_detailed(
    raster: &Raster,
    page_size: (f32, f32),
    blocks: &[TextBlock],
    images: &[ImageRect],
    drawings: &[DrawingGroup],
    scanned: bool,
    first_id: u32,
) -> (Vec<Region>, Vec<String>) {
    let mut regions = Vec::new();
    let mut rejected = Vec::new();
    let thresholds = FigureThresholds::default();

    if scanned {
        for mut region in detect_scanned_figures(raster, page_size, blocks, &[], first_id) {
            if let Some(reason) = book_text_guard(raster, region.rect, blocks) {
                rejected.push(reason);
                continue;
            }
            region.id = first_id + regions.len() as u32;
            regions.push(region);
        }
    } else {
        for candidate in figure_candidates(page_size, images, drawings) {
            if let Some(reason) = vector_rejection(
                raster,
                candidate.rect,
                candidate.drawing,
                blocks,
                images,
                drawings,
                &thresholds,
            ) {
                rejected.push(reason);
                continue;
            }

            let candidate_rect = candidate.rect;
            let mut rect = candidate_rect;
            for block in blocks {
                if matches!(
                    block.kind,
                    BlockKind::Caption | BlockKind::RunningHeader | BlockKind::Code
                ) {
                    continue;
                }
                if is_figure_caption_text(&block.text) || is_table_caption_text(&block.text) {
                    continue;
                }
                let label_overlap = {
                    let text = block.text.trim();
                    text.chars().count() <= BOOK_LABEL_MAX_CHARS
                        && text.split_whitespace().count() <= BOOK_LABEL_MAX_WORDS
                        && intersection_area(candidate_rect, block.rect)
                            >= 0.4 * block.rect.area().max(f32::EPSILON)
                };
                if centre_inside(candidate_rect, block.rect)
                    || nearby_book_label(candidate_rect, block)
                    || label_overlap
                {
                    rect = rect.union(&block.rect);
                }
            }
            let rect = trim_figure_captions(rect.clamp(page_size.0, page_size.1), blocks);
            regions.push(Region {
                id: first_id + regions.len() as u32,
                kind: RegionKind::Figure,
                rect,
                system_ids: Vec::new(),
                caption: None,
                source: RegionSource::Auto,
                angle_deg: None,
                math: None,
            });
        }
    }

    attach_book_captions(&mut regions, blocks, page_size);
    (regions, rejected)
}

/// A generous image placement can cover the caption line and body prose laid
/// out below the drawing. Captions are text blocks attached to the figure, so
/// trim the figure to stop before (or after) a caption that falls inside it.
fn trim_figure_captions(mut rect: Rect, blocks: &[TextBlock]) -> Rect {
    let mid = rect.y0 + rect.height() * 0.5;
    for block in blocks {
        if !(is_figure_caption_text(&block.text) || is_table_caption_text(&block.text)) {
            continue;
        }
        if !centre_inside(rect, block.rect) {
            continue;
        }
        if block.rect.y0 >= mid && block.rect.y0 > rect.y0 {
            rect.y1 = rect.y1.min((block.rect.y0 - 1.0).max(rect.y0 + 1.0));
        } else if block.rect.y1 <= mid && block.rect.y1 < rect.y1 {
            rect.y0 = rect.y0.max((block.rect.y1 + 1.0).min(rect.y1 - 1.0));
        }
    }
    rect
}

fn vector_rejection(
    raster: &Raster,
    rect: Rect,
    drawing: bool,
    blocks: &[TextBlock],
    images: &[ImageRect],
    drawings: &[DrawingGroup],
    thresholds: &FigureThresholds,
) -> Option<String> {
    if code_overlap(rect, blocks) >= 0.50 {
        return Some("overlaps code listing".to_owned());
    }
    if is_ruled_table(raster, rect, blocks) {
        return Some("ruled table grid".to_owned());
    }
    if drawing && is_background_panel(rect, images, drawings) {
        return Some("background panel".to_owned());
    }
    // Captions live inside diagrams legitimately and are attached separately.
    // Short diagram labels may add up past max_text_chars without making the
    // candidate a text panel; require either substantial text density or a
    // large amount of text before rejecting.
    let inside: Vec<&TextBlock> = blocks
        .iter()
        .filter(|block| centre_inside(rect, block.rect))
        .filter(|block| {
            !matches!(
                block.kind,
                BlockKind::Caption | BlockKind::RunningHeader | BlockKind::Code
            ) && !is_figure_caption_text(&block.text)
                && !is_table_caption_text(&block.text)
        })
        .collect();
    let text_chars: usize = inside.iter().map(|block| block.text.chars().count()).sum();
    let text_area: f32 = inside
        .iter()
        .map(|block| intersection_area(rect, block.rect))
        .sum();
    let coverage = text_area / rect.area().max(f32::EPSILON);
    if text_chars > thresholds.max_text_chars
        && (coverage >= 0.30 || text_chars > thresholds.max_text_chars * 3)
    {
        return Some(format!("too much text ({text_chars} chars)"));
    }
    None
}

fn book_text_guard(raster: &Raster, rect: Rect, blocks: &[TextBlock]) -> Option<String> {
    if code_overlap(rect, blocks) >= 0.50 {
        return Some("overlaps code listing".to_owned());
    }
    if is_ruled_table(raster, rect, blocks) {
        return Some("ruled table grid".to_owned());
    }
    None
}

fn code_overlap(rect: Rect, blocks: &[TextBlock]) -> f32 {
    let covered: f32 = blocks
        .iter()
        .filter(|block| block.kind == BlockKind::Code)
        .map(|block| intersection_area(rect, block.rect))
        .sum();
    covered / rect.area().max(f32::EPSILON)
}

fn is_ruled_table(raster: &Raster, rect: Rect, blocks: &[TextBlock]) -> bool {
    let cells = blocks
        .iter()
        .filter(|block| centre_inside(rect, block.rect))
        .count();
    if cells < 2 {
        return false;
    }
    let (x0, y0, x1, y1) = raster.pixel_bounds(rect);
    if x1 <= x0 || y1 <= y0 {
        return false;
    }
    let horizontal = horizontal_rule_count(raster, x0, x1, y0, y1);
    let vertical = vertical_rule_count(raster, x0, x1, y0, y1);
    horizontal >= 3 && vertical >= 2
}

fn horizontal_rule_count(raster: &Raster, x0: u32, x1: u32, y0: u32, y1: u32) -> usize {
    let min_run = ((x1 - x0) as f32 * 0.80).ceil() as usize;
    let mut count = 0usize;
    let mut previous = false;
    for y in y0..y1 {
        let mut run = 0usize;
        let mut longest = 0usize;
        for x in x0..x1 {
            if raster.is_ink(x, y) {
                run += 1;
                longest = longest.max(run);
            } else {
                run = 0;
            }
        }
        let rule = longest >= min_run;
        if rule && !previous {
            count += 1;
        }
        previous = rule;
    }
    count
}

fn vertical_rule_count(raster: &Raster, x0: u32, x1: u32, y0: u32, y1: u32) -> usize {
    let min_run = ((y1 - y0) as f32 * 0.75).ceil() as usize;
    let mut count = 0usize;
    let mut previous = false;
    for x in x0..x1 {
        let mut run = 0usize;
        let mut longest = 0usize;
        for y in y0..y1 {
            if raster.is_ink(x, y) {
                run += 1;
                longest = longest.max(run);
            } else {
                run = 0;
            }
        }
        let rule = longest >= min_run;
        if rule && !previous {
            count += 1;
        }
        previous = rule;
    }
    count
}

fn is_background_panel(rect: Rect, images: &[ImageRect], drawings: &[DrawingGroup]) -> bool {
    if images
        .iter()
        .any(|image| intersection_area(rect, image.rect) > 1.0)
    {
        return false;
    }
    let groups: Vec<&DrawingGroup> = drawings
        .iter()
        .filter(|group| intersection_area(rect, group.rect) > 1.0)
        .collect();
    if groups.is_empty() {
        return false;
    }
    let non_background = groups
        .iter()
        .filter(|group| !is_background_group(group, rect))
        .count();
    non_background < 2
}

fn is_background_group(group: &DrawingGroup, candidate: Rect) -> bool {
    let candidate_area = candidate.area().max(f32::EPSILON);
    let overlap = intersection_area(group.rect, candidate);
    overlap / candidate_area >= 0.75
}

fn centre_inside(outer: Rect, inner: Rect) -> bool {
    let (cx, cy) = inner.centre();
    cx >= outer.x0 && cx <= outer.x1 && cy >= outer.y0 && cy <= outer.y1
}

fn intersection_area(a: Rect, b: Rect) -> f32 {
    let width = (a.x1.min(b.x1) - a.x0.max(b.x0)).max(0.0);
    let height = (a.y1.min(b.y1) - a.y0.max(b.y0)).max(0.0);
    width * height
}

const BOOK_CAPTION_GAP_PT: f32 = 40.0;
const BOOK_LABEL_MARGIN_PT: f32 = 12.0;
const BOOK_LABEL_MAX_CHARS: usize = 48;
const BOOK_LABEL_MAX_WORDS: usize = 8;

/// Short labels sitting just above a vector diagram are part of the diagram
/// even when their centre falls outside the drawing cluster.
fn nearby_book_label(candidate: Rect, block: &TextBlock) -> bool {
    let text = block.text.trim();
    let chars = text.chars().count();
    let words = text.split_whitespace().count();
    if chars == 0 || chars > BOOK_LABEL_MAX_CHARS || words > BOOK_LABEL_MAX_WORDS {
        return false;
    }
    let (cx, _) = block.rect.centre();
    if cx < candidate.x0 || cx > candidate.x1 {
        return false;
    }
    let gap = candidate.y0 - block.rect.y1;
    block.rect.y1 <= candidate.y0 + 0.5 && (-0.5..=BOOK_LABEL_MARGIN_PT).contains(&gap)
}

/// Classifies book figure/table labels and short adjacent caption lines as
/// `Caption` blocks without absorbing them into a region.
pub fn classify_book_captions(blocks: &mut [TextBlock], regions: &[Region], page_size: (f32, f32)) {
    for block in blocks.iter_mut() {
        if matches!(block.kind, BlockKind::Code | BlockKind::RunningHeader) {
            continue;
        }
        if regions.iter().any(|region| {
            region.kind == RegionKind::Figure && centre_inside(region.rect, block.rect)
        }) {
            continue;
        }
        let text = block.text.trim().to_owned();
        if is_caption_text(&text) {
            block.text = text;
            block.kind = BlockKind::Caption;
            continue;
        }
        let structural = matches!(block.kind, BlockKind::Prose | BlockKind::Subheading)
            && regions.iter().any(|region| {
                region.kind == RegionKind::Figure
                    && structural_caption_match(block, region.rect, page_size)
                    && vertical_caption_gap(block.rect, region.rect).is_some()
            });
        if structural {
            block.text = text;
            block.kind = BlockKind::Caption;
        }
    }
}

pub(crate) fn attach_book_captions(
    regions: &mut [Region],
    blocks: &[TextBlock],
    page_size: (f32, f32),
) {
    let mut used: Vec<usize> = Vec::new();
    let figure_rects: Vec<Rect> = regions
        .iter()
        .filter(|region| region.kind == RegionKind::Figure)
        .map(|region| region.rect)
        .collect();
    for region in regions.iter_mut() {
        if region.kind != RegionKind::Figure || region.caption.is_some() {
            continue;
        }
        let candidates: Vec<(usize, &TextBlock)> = blocks
            .iter()
            .enumerate()
            .filter(|(index, _)| !used.contains(index))
            .filter(|(_, block)| !is_table_caption_text(&block.text))
            .filter(|(_, block)| {
                !figure_rects
                    .iter()
                    .any(|rect| centre_inside(*rect, block.rect))
            })
            .filter(|(_, block)| {
                is_figure_caption_text(&block.text)
                    || block.kind == BlockKind::Caption
                    || structural_caption_match(block, region.rect, page_size)
            })
            .collect();
        let labelled = |block: &TextBlock| {
            is_figure_caption_text(&block.text) || block.kind == BlockKind::Caption
        };
        let chosen = candidates
            .iter()
            .filter(|(_, block)| labelled(block))
            .filter_map(|(index, block)| {
                let gap = vertical_caption_gap(block.rect, region.rect)
                    .or_else(|| side_caption_gap(block.rect, region.rect))
                    .or_else(|| margin_caption_gap(block.rect, region.rect, page_size));
                gap.map(|gap| (gap, *index, *block))
            })
            .min_by(|(a, ai, _), (b, bi, _)| {
                a.0.cmp(&b.0)
                    .then_with(|| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
                    .then_with(|| ai.cmp(bi))
            })
            .or_else(|| {
                candidates
                    .iter()
                    .filter(|(_, block)| {
                        !labelled(block)
                            && structural_caption_match(block, region.rect, page_size)
                    })
                    .filter_map(|(index, block)| {
                        vertical_caption_gap(block.rect, region.rect)
                            .map(|gap| (gap, *index, *block))
                    })
                    .min_by(|(a, ai, _), (b, bi, _)| {
                        a.0.cmp(&b.0)
                            .then_with(|| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
                            .then_with(|| ai.cmp(bi))
                    })
            });
        if let Some((_, index, caption)) = chosen {
            used.push(index);
            region.caption = Some(caption.text.trim().to_owned());
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CaptionLabel {
    Figure,
    Table,
}

fn caption_label(text: &str) -> Option<CaptionLabel> {
    let trimmed = text.trim();
    let lower = trimmed.to_lowercase();
    let labels = [
        ("figure", CaptionLabel::Figure),
        ("figura", CaptionLabel::Figure),
        ("abbildung", CaptionLabel::Figure),
        ("fig.", CaptionLabel::Figure),
        ("fig", CaptionLabel::Figure),
        ("table", CaptionLabel::Table),
        ("tabla", CaptionLabel::Table),
    ];
    for (prefix, kind) in labels {
        if lower.starts_with(prefix) {
            let rest = trimmed[prefix.len()..].trim_start_matches(':').trim_start();
            if rest.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
                return Some(kind);
            }
        }
    }
    None
}

pub fn is_caption_text(text: &str) -> bool {
    caption_label(text).is_some() || crate::textflow::is_caption(text)
}

fn is_figure_caption_text(text: &str) -> bool {
    caption_label(text) == Some(CaptionLabel::Figure)
}

fn is_table_caption_text(text: &str) -> bool {
    caption_label(text) == Some(CaptionLabel::Table)
}

fn structural_caption_match(block: &TextBlock, region: Rect, _page_size: (f32, f32)) -> bool {
    if matches!(
        block.kind,
        BlockKind::Code
            | BlockKind::Heading
            | BlockKind::Footnote
            | BlockKind::ListItem
            | BlockKind::RunningHeader
    ) {
        return false;
    }
    let text = block.text.trim();
    if text.is_empty() || text.chars().count() > 120 || text.split_whitespace().count() > 16 {
        return false;
    }
    if block.rect.width() > region.width() * 0.95 {
        return false;
    }
    let (region_cx, _) = region.centre();
    let (block_cx, _) = block.rect.centre();
    let centred = (block_cx - region_cx).abs() <= region.width() * 0.15;
    let indented = block.rect.x0 >= region.x0 + region.width() * 0.08
        && block.rect.width() <= region.width() * 0.85;
    centred || indented
}

/// Returns `(side_priority, gap)` where below is preferred over above.
fn vertical_caption_gap(block: Rect, region: Rect) -> Option<(u8, f32)> {
    let overlap = region.x1.min(block.x1) - region.x0.max(block.x0);
    let narrower = region.width().min(block.width());
    if narrower <= 0.0 || overlap / narrower < 0.5 {
        return None;
    }
    let below = block.y0 - region.y1;
    if (-1.0..=BOOK_CAPTION_GAP_PT).contains(&below) {
        return Some((0, below.max(0.0)));
    }
    let above = region.y0 - block.y1;
    if (-1.0..=BOOK_CAPTION_GAP_PT).contains(&above) {
        return Some((1, above.max(0.0)));
    }
    None
}

/// Side-by-side captions in two-column layouts, vertically overlapping the
/// figure and separated by a small gap.
fn side_caption_gap(block: Rect, region: Rect) -> Option<(u8, f32)> {
    let vertical_overlap = region.y1.min(block.y1) - region.y0.max(block.y0);
    if vertical_overlap <= 0.0 {
        return None;
    }
    let horizontal = (region.x0 - block.x1).max(block.x0 - region.x1);
    if (-1.0..=BOOK_CAPTION_GAP_PT).contains(&horizontal) {
        return Some((2, horizontal.max(0.0)));
    }
    None
}

/// Fallback for figure captions set in a side margin column, aligned with the
/// top or bottom of the figure and separated by the gutter.
fn margin_caption_gap(
    block: Rect,
    region: Rect,
    page_size: (f32, f32),
) -> Option<(u8, f32)> {
    let vertical = if block.y1 <= region.y0 + 0.5 {
        region.y0 - block.y1
    } else if block.y0 >= region.y1 - 0.5 {
        block.y0 - region.y1
    } else {
        0.0
    };
    if vertical > BOOK_CAPTION_GAP_PT {
        return None;
    }
    let horizontal = (region.x0 - block.x1)
        .max(block.x0 - region.x1)
        .max(0.0);
    if horizontal > page_size.0 * 0.25 {
        return None;
    }
    Some((3, vertical + horizontal))
}

fn component_density(component: Component, scale: f32, cell_px: u32) -> f32 {
    let width = (component.rect.width() * scale / cell_px as f32)
        .ceil()
        .max(1.0) as usize;
    let height = (component.rect.height() * scale / cell_px as f32)
        .ceil()
        .max(1.0) as usize;
    component.cells as f32 / (width * height) as f32
}

fn text_coverage(rect: Rect, text: &[TextBlock]) -> f32 {
    let mut area = 0.0;
    for block in text {
        let width = (rect.x1.min(block.rect.x1) - rect.x0.max(block.rect.x0)).max(0.0);
        let height = (rect.y1.min(block.rect.y1) - rect.y0.max(block.rect.y0)).max(0.0);
        area += width * height;
    }
    area / rect.area().max(f32::EPSILON)
}

fn score_overlap(rect: Rect, regions: &[Region]) -> f32 {
    let mut overlap = 0.0;
    for region in regions {
        if region.kind != RegionKind::Score {
            continue;
        }
        let width = (rect.x1.min(region.rect.x1) - rect.x0.max(region.rect.x0)).max(0.0);
        let height = (rect.y1.min(region.rect.y1) - rect.y0.max(region.rect.y0)).max(0.0);
        overlap += width * height;
    }
    overlap / rect.area().max(f32::EPSILON)
}

fn point_inside(x: f32, y: f32, rect: Rect) -> bool {
    x >= rect.x0 && x <= rect.x1 && y >= rect.y0 && y <= rect.y1
}

fn ink_components(
    raster: &Raster,
    text: &[TextBlock],
    score_regions: &[Region],
    thresholds: Thresholds,
) -> Vec<Component> {
    let cell = thresholds.cell_px;
    let columns = raster.width.div_ceil(cell);
    let rows = raster.height.div_ceil(cell);
    let mut occupied = vec![false; columns as usize * rows as usize];
    let mask_margin = thresholds.mask_margin_pt;

    for gy in 0..rows {
        for gx in 0..columns {
            let x0 = gx * cell;
            let y0 = gy * cell;
            let x1 = (x0 + cell).min(raster.width);
            let y1 = (y0 + cell).min(raster.height);
            let rect = Rect::new(
                x0 as f32 / raster.scale,
                y0 as f32 / raster.scale,
                x1 as f32 / raster.scale,
                y1 as f32 / raster.scale,
            )
            .expand(mask_margin, mask_margin);
            if text.iter().any(|block| rect.intersects(&block.rect))
                || score_regions
                    .iter()
                    .any(|region| rect.intersects(&region.rect))
            {
                continue;
            }
            let mut ink = false;
            for y in y0..y1 {
                for x in x0..x1 {
                    if raster.is_ink(x, y) {
                        ink = true;
                        break;
                    }
                }
                if ink {
                    break;
                }
            }
            occupied[gy as usize * columns as usize + gx as usize] = ink;
        }
    }

    let mut visited = vec![false; occupied.len()];
    let mut components = Vec::new();
    for start in 0..occupied.len() {
        if !occupied[start] || visited[start] {
            continue;
        }
        let mut stack = vec![start];
        visited[start] = true;
        let mut min_x = u32::MAX;
        let mut min_y = u32::MAX;
        let mut max_x = 0u32;
        let mut max_y = 0u32;
        let mut cells = 0usize;
        while let Some(index) = stack.pop() {
            let x = (index % columns as usize) as u32;
            let y = (index / columns as usize) as u32;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            cells += 1;
            for (nx, ny) in [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ] {
                if nx >= columns || ny >= rows {
                    continue;
                }
                let next = ny as usize * columns as usize + nx as usize;
                if occupied[next] && !visited[next] {
                    visited[next] = true;
                    stack.push(next);
                }
            }
        }
        components.push(Component {
            rect: Rect::new(
                min_x as f32 * cell as f32 / raster.scale,
                min_y as f32 * cell as f32 / raster.scale,
                (max_x + 1) as f32 * cell as f32 / raster.scale,
                (max_y + 1) as f32 * cell as f32 / raster.scale,
            ),
            cells,
        });
    }
    components
}

fn merge_components(mut components: Vec<Component>, gap: f32) -> Vec<Component> {
    loop {
        let mut changed = false;
        let mut next = Vec::new();
        while let Some(current) = components.pop() {
            let mut merged = current;
            let mut index = 0;
            while index < components.len() {
                let other = components[index];
                if near(merged.rect, other.rect, gap) {
                    merged = Component {
                        rect: merged.rect.union(&other.rect),
                        cells: merged.cells + other.cells,
                    };
                    components.remove(index);
                    changed = true;
                } else {
                    index += 1;
                }
            }
            next.push(merged);
        }
        components = next;
        if !changed {
            break;
        }
    }
    components
}

fn near(a: Rect, b: Rect, gap: f32) -> bool {
    a.x0 <= b.x1 + gap && a.x1 + gap >= b.x0 && a.y0 <= b.y1 + gap && a.y1 + gap >= b.y0
}

trait ClampRect {
    fn clamp(self, width: f32, height: f32) -> Self;
}

impl ClampRect for Rect {
    fn clamp(self, width: f32, height: f32) -> Self {
        Rect::new(
            self.x0.max(0.0),
            self.y0.max(0.0),
            self.x1.min(width),
            self.y1.min(height),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BlockKind;

    fn raster(width: u32, height: u32) -> Raster {
        Raster {
            width,
            height,
            data: vec![255; width as usize * height as usize],
            dpi: 72.0,
            scale: 1.0,
            ink_threshold: 200,
        }
    }

    fn fill(raster: &mut Raster, rect: Rect) {
        for y in rect.y0 as u32..rect.y1 as u32 {
            for x in rect.x0 as u32..rect.x1 as u32 {
                raster.data[(y * raster.width + x) as usize] = 0;
            }
        }
    }

    fn text_block(text: &str, rect: Rect) -> TextBlock {
        TextBlock {
            id: 1,
            rect,
            text: text.to_owned(),
            kind: BlockKind::Prose,
            translation: None,
        }
    }

    #[test]
    fn a_large_photo_becomes_a_figure() {
        let mut raster = raster(400, 400);
        fill(&mut raster, Rect::new(40.0, 220.0, 360.0, 370.0));
        let figures = detect_scanned_figures(&raster, (400.0, 400.0), &[], &[], 1);
        assert_eq!(figures.len(), 1, "{figures:?}");
        assert_eq!(figures[0].kind, RegionKind::Figure);
        assert!(figures[0].rect.x0 <= 40.0);
        assert!(figures[0].rect.y0 <= 220.0);
        assert!(figures[0].rect.x1 >= 360.0);
        assert!(figures[0].rect.y1 >= 370.0);
    }

    #[test]
    fn a_text_only_page_has_no_figure() {
        let mut raster = raster(400, 400);
        fill(&mut raster, Rect::new(40.0, 40.0, 360.0, 50.0));
        let text = vec![text_block(
            "A line of prose",
            Rect::new(40.0, 35.0, 360.0, 55.0),
        )];
        let figures = detect_scanned_figures(&raster, (400.0, 400.0), &text, &[], 1);
        assert!(figures.is_empty(), "{figures:?}");
    }

    #[test]
    fn a_text_panel_is_not_a_figure() {
        let mut raster = raster(400, 400);
        fill(&mut raster, Rect::new(40.0, 220.0, 360.0, 370.0));
        let text = (0..8)
            .map(|index| {
                text_block(
                    "A line of text inside the panel",
                    Rect::new(
                        50.0,
                        225.0 + index as f32 * 17.0,
                        350.0,
                        238.0 + index as f32 * 17.0,
                    ),
                )
            })
            .collect::<Vec<_>>();
        let figures = detect_scanned_figures(&raster, (400.0, 400.0), &text, &[], 1);
        assert!(figures.is_empty(), "{figures:?}");
    }

    #[test]
    fn a_score_region_is_not_a_figure() {
        let mut raster = raster(400, 400);
        fill(&mut raster, Rect::new(40.0, 150.0, 360.0, 190.0));
        let score = Region {
            id: 1,
            kind: RegionKind::Score,
            rect: Rect::new(35.0, 145.0, 365.0, 195.0),
            system_ids: vec![0],
            caption: None,
            source: RegionSource::Auto,
            angle_deg: None,
            math: None,
        };
        let figures = detect_scanned_figures(&raster, (400.0, 400.0), &[], &[score], 2);
        assert!(figures.is_empty(), "{figures:?}");
    }
}
