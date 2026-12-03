//! Findings: pages that need a human decision.
//!
//! Detection records *why* a page looks wrong or incomplete; the editor turns
//! the list into a review queue. Findings are page-level on purpose: the user
//! decides in context what the figure or the missing text is.

use crate::model::{Finding, FindingKind, Page};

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
