//! Figures: photos and diagrams that the staff detector cannot see.
//!
//! The page is turned into an occupancy grid of ink cells. Everything that
//! already has an owner (text blocks and score regions) is masked, so what
//! remains is the ink of an illustration, a photo or a diagram. Large, dense
//! clusters become figures; their labels are absorbed by the caller's usual
//! text pass.

use std::collections::VecDeque;

use crate::model::{PageKind, Rect, Region, RegionKind, RegionSource, TextBlock};
use crate::raster::Raster;

#[derive(Debug, Clone, Copy)]
pub struct Thresholds {
    /// Side of one occupancy cell, in raster pixels.
    pub cell_px: u32,
    /// Ink pixels a cell needs before it counts as occupied.
    pub cell_ink_min: u32,
    /// Grows the text and score masks so a glyph touching a figure is not ink.
    pub mask_margin_pt: f32,
    /// Components this close (in both axes) belong to one picture.
    pub merge_gap_pt: f32,
    pub min_width_fraction: f32,
    pub min_height_fraction: f32,
    pub min_area_fraction: f32,
    /// Occupied cells over cells in the candidate's box.
    pub min_density: f32,
    /// Share of the candidate that may sit on a score region.
    pub max_score_overlap: f32,
    pub pad_pt: f32,
    /// Line-art diagrams carry their labels in a ring just outside the ink.
    pub label_margin_pt: f32,
    pub label_max_chars: usize,
    /// Only sparse candidates (diagrams) take the label ring; a photo does not.
    pub label_max_density: f32,
}

impl Default for Thresholds {
    fn default() -> Self {
        Self {
            cell_px: 4,
            cell_ink_min: 1,
            mask_margin_pt: 2.0,
            merge_gap_pt: 24.0,
            min_width_fraction: 0.18,
            min_height_fraction: 0.18,
            min_area_fraction: 0.05,
            min_density: 0.02,
            max_score_overlap: 0.15,
            pad_pt: 3.0,
            label_margin_pt: 24.0,
            label_max_chars: 6,
            label_max_density: 0.15,
        }
    }
}

pub fn detect_figures(
    raster: &Raster,
    size: (f32, f32),
    blocks: &[TextBlock],
    scores: &[Region],
    kind: PageKind,
    first_id: u32,
) -> Vec<Region> {
    if kind == PageKind::Scanned {
        return Vec::new();
    }

    let thresholds = Thresholds::default();
    let grid = Grid::new(raster, &thresholds);
    let mut masked = vec![false; grid.columns * grid.rows];

    for block in blocks {
        grid.mask(&mut masked, block.rect, thresholds.mask_margin_pt);
    }
    for region in scores {
        grid.mask(&mut masked, region.rect, thresholds.mask_margin_pt);
    }

    let occupancy = grid.occupancy(raster, &masked, &thresholds);
    let components = grid.components(&occupancy);
    let merged = merge(components, thresholds.merge_gap_pt, &grid);

    let mut figures: Vec<Rect> = Vec::new();
    for candidate in merged {
        if !grid.large_enough(candidate.rect, &thresholds) {
            continue;
        }
        let density = grid.density(candidate.rect, &occupancy);
        if density < thresholds.min_density {
            continue;
        }
        let overlap = score_overlap(candidate.rect, scores);
        if overlap > thresholds.max_score_overlap {
            continue;
        }

        let grown = clamp(
            candidate
                .rect
                .expand(thresholds.pad_pt, thresholds.pad_pt),
            size,
        );
        let grown = grown.union(&labels_inside(blocks, grown));
        let grown = if density < thresholds.label_max_density {
            grown.union(&ring_labels(blocks, grown, &thresholds))
        } else {
            grown
        };
        if !grid.large_enough(grown, &thresholds) {
            continue;
        }
        figures.push(grown);
    }

    figures.sort_by(|a, b| a.y0.total_cmp(&b.y0));
    figures
        .into_iter()
        .enumerate()
        .map(|(index, rect)| Region {
            id: first_id + index as u32,
            kind: RegionKind::Figure,
            rect,
            system_ids: Vec::new(),
            caption: None,
            source: RegionSource::Auto,
        })
        .collect()
}

/// The union of every text block whose centre sits inside the figure: labels
/// drawn over a diagram, never the prose beside it.
fn labels_inside(blocks: &[TextBlock], rect: Rect) -> Rect {
    let mut union = rect;
    for block in blocks {
        let (cx, cy) = block.rect.centre();
        if cx >= rect.x0 && cx <= rect.x1 && cy >= rect.y0 && cy <= rect.y1 {
            union = union.union(&block.rect);
        }
    }
    union
}

/// Labels set around a diagram: short text just outside its ink.
fn ring_labels(blocks: &[TextBlock], rect: Rect, thresholds: &Thresholds) -> Rect {
    let ring = rect.expand(thresholds.label_margin_pt, thresholds.label_margin_pt);
    let mut union = rect;
    for block in blocks {
        if block.text.trim().chars().count() > thresholds.label_max_chars {
            continue;
        }
        if ring.intersects(&block.rect) {
            union = union.union(&block.rect);
        }
    }
    union
}

fn score_overlap(rect: Rect, scores: &[Region]) -> f32 {
    if rect.area() <= 0.0 {
        return 0.0;
    }
    let mut covered = 0.0;
    for score in scores {
        let width = rect.x1.min(score.rect.x1) - rect.x0.max(score.rect.x0);
        let height = rect.y1.min(score.rect.y1) - rect.y0.max(score.rect.y0);
        if width > 0.0 && height > 0.0 {
            covered += width * height;
        }
    }
    (covered / rect.area()).min(1.0)
}

fn clamp(rect: Rect, size: (f32, f32)) -> Rect {
    Rect::new(
        rect.x0.max(0.0),
        rect.y0.max(0.0),
        rect.x1.min(size.0),
        rect.y1.min(size.1),
    )
}

#[derive(Clone, Copy)]
struct Component {
    rect: Rect,
    cells: usize,
}

fn merge(mut components: Vec<Component>, gap: f32, grid: &Grid) -> Vec<Component> {
    // A speck that is close to a picture is noise, not part of it; without this
    // guard, stray punctuation could chain two distant figures together.
    let speck = 2;

    loop {
        let mut merged = true;
        let mut next: Vec<Component> = Vec::with_capacity(components.len());
        'outer: while let Some(first) = components.pop() {
            for other in &mut components {
                if first.cells < speck && other.cells < speck {
                    continue;
                }
                if near(first.rect, other.rect, gap) {
                    other.rect = other.rect.union(&first.rect);
                    other.cells += first.cells;
                    merged = false;
                    continue 'outer;
                }
            }
            next.push(first);
        }
        components = next;
        if merged {
            break;
        }
    }

    components
}

fn near(a: Rect, b: Rect, gap: f32) -> bool {
    a.x1 + gap >= b.x0 && b.x1 + gap >= a.x0 && a.y1 + gap >= b.y0 && b.y1 + gap >= a.y0
}

struct Grid {
    width: u32,
    height: u32,
    columns: usize,
    rows: usize,
    cell_px: u32,
    scale: f32,
}

impl Grid {
    fn new(raster: &Raster, thresholds: &Thresholds) -> Self {
        let cell = thresholds.cell_px.max(1);
        Self {
            width: raster.width,
            height: raster.height,
            columns: raster.width.div_ceil(cell) as usize,
            rows: raster.height.div_ceil(cell) as usize,
            cell_px: cell,
            scale: raster.scale,
        }
    }

    fn mask(&self, masked: &mut [bool], rect: Rect, margin: f32) {
        let rect = rect.expand(margin, margin);
        let (x0, y0, x1, y1) = self.pixel_bounds(rect);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let cx0 = x0 / self.cell_px;
        let cy0 = y0 / self.cell_px;
        let cx1 = (x1 - 1) / self.cell_px;
        let cy1 = (y1 - 1) / self.cell_px;
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                masked[cy as usize * self.columns + cx as usize] = true;
            }
        }
    }

    fn pixel_bounds(&self, rect: Rect) -> (u32, u32, u32, u32) {
        let x0 = (rect.x0 * self.scale).floor().max(0.0) as u32;
        let y0 = (rect.y0 * self.scale).floor().max(0.0) as u32;
        let x1 = (rect.x1 * self.scale).ceil().min(self.width as f32) as u32;
        let y1 = (rect.y1 * self.scale).ceil().min(self.height as f32) as u32;
        (x0.min(x1), y0.min(y1), x1, y1)
    }

    fn occupancy(
        &self,
        raster: &Raster,
        masked: &[bool],
        thresholds: &Thresholds,
    ) -> Vec<bool> {
        let mut occupancy = vec![false; self.columns * self.rows];
        for cy in 0..self.rows {
            for cx in 0..self.columns {
                let index = cy * self.columns + cx;
                if masked[index] {
                    continue;
                }
                let x0 = cx as u32 * self.cell_px;
                let y0 = cy as u32 * self.cell_px;
                let x1 = (x0 + self.cell_px).min(self.width);
                let y1 = (y0 + self.cell_px).min(self.height);
                let mut ink = 0;
                'rows: for y in y0..y1 {
                    for x in x0..x1 {
                        if raster.is_ink(x, y) {
                            ink += 1;
                            if ink >= thresholds.cell_ink_min {
                                occupancy[index] = true;
                                break 'rows;
                            }
                        }
                    }
                }
            }
        }
        occupancy
    }

    fn components(&self, occupancy: &[bool]) -> Vec<Component> {
        let mut seen = vec![false; occupancy.len()];
        let mut components = Vec::new();

        for start in 0..occupancy.len() {
            if !occupancy[start] || seen[start] {
                continue;
            }
            let mut queue = VecDeque::from([start]);
            seen[start] = true;
            let mut min_x = usize::MAX;
            let mut min_y = usize::MAX;
            let mut max_x = 0;
            let mut max_y = 0;
            let mut cells = 0;

            while let Some(index) = queue.pop_front() {
                let x = index % self.columns;
                let y = index / self.columns;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
                cells += 1;

                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx < 0 || ny < 0 || nx >= self.columns as i32 || ny >= self.rows as i32 {
                        continue;
                    }
                    let next = ny as usize * self.columns + nx as usize;
                    if occupancy[next] && !seen[next] {
                        seen[next] = true;
                        queue.push_back(next);
                    }
                }
            }

            let x0 = min_x as f32 * self.cell_px as f32 / self.scale;
            let y0 = min_y as f32 * self.cell_px as f32 / self.scale;
            let x1 = (max_x as f32 + 1.0) * self.cell_px as f32 / self.scale;
            let y1 = (max_y as f32 + 1.0) * self.cell_px as f32 / self.scale;
            components.push(Component {
                rect: Rect::new(x0, y0, x1, y1),
                cells,
            });
        }

        components
    }

    fn large_enough(&self, rect: Rect, thresholds: &Thresholds) -> bool {
        let (page_width, page_height) =
            (self.width as f32 / self.scale, self.height as f32 / self.scale);
        let width = rect.width();
        let height = rect.height();
        if width < page_width * thresholds.min_width_fraction
            || height < page_height * thresholds.min_height_fraction
            || rect.area() < page_width * page_height * thresholds.min_area_fraction
        {
            return false;
        }
        let aspect = width / height.max(f32::EPSILON);
        (1.0 / 8.0..=8.0).contains(&aspect)
    }

    fn density(&self, rect: Rect, occupancy: &[bool]) -> f32 {
        let (x0, y0, x1, y1) = self.pixel_bounds(rect);
        if x1 <= x0 || y1 <= y0 {
            return 0.0;
        }
        let cx0 = x0 / self.cell_px;
        let cy0 = y0 / self.cell_px;
        let cx1 = (x1 - 1) / self.cell_px;
        let cy1 = (y1 - 1) / self.cell_px;
        let total = ((cx1 - cx0 + 1) as usize) * ((cy1 - cy0 + 1) as usize);
        if total == 0 {
            return 0.0;
        }
        let mut occupied = 0;
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                if occupancy[cy as usize * self.columns + cx as usize] {
                    occupied += 1;
                }
            }
        }
        occupied as f32 / total as f32
    }
}
