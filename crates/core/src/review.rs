//! Findings: pages that need a human decision.
//!
//! Detection records *why* a page looks wrong or incomplete; the editor turns
//! the list into a review queue. Findings are page-level on purpose: the user
//! decides in context what the figure or the missing text is.

use crate::model::{Finding, FindingKind, Page, Rect};
use crate::pdf::{DrawingGroup, ImageRect};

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

/// Record one `PossibleFigure` finding when an image placement or a drawing
/// cluster looks like a photo or a diagram.
pub fn attach_figure(
    page: &mut Page,
    page_size: (f32, f32),
    images: &[ImageRect],
    drawings: &[DrawingGroup],
) {
    let thresholds = FigureThresholds::default();
    let mut candidates: Vec<Candidate> = images
        .iter()
        .map(|image| Candidate {
            rect: image.rect,
            items: 0,
            drawing: false,
        })
        .collect();
    candidates.extend(drawing_clusters(drawings, thresholds.cluster_gap_pt));

    let count = candidates
        .iter()
        .filter(|candidate| is_figure(**candidate, page, page_size, &thresholds))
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

fn is_figure(
    candidate: Candidate,
    page: &Page,
    page_size: (f32, f32),
    thresholds: &FigureThresholds,
) -> bool {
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
    if candidate.drawing && candidate.items < thresholds.min_drawing_items {
        return false;
    }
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

        if let Some(system) = page.systems.iter().find(|system| system.angle_deg.abs() > 1.0) {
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
            let ratio = if region.rect.width() > 0.0 {
                region.rect.height() / region.rect.width()
            } else {
                0.0
            };
            if !(0.03..=0.90).contains(&ratio) {
                page.findings.push(Finding {
                    kind: FindingKind::RegionAspectOutlier,
                    detail: format!("region {} ratio {ratio:.3}", region.id),
                });
            }
        }
    }
}

/// Area overlap. Shared borders count as clear: a crop that ends where a line
/// starts does not cut it.
fn overlaps_area(a: &crate::model::Rect, b: &crate::model::Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}
