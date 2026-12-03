//! Report: what the pipeline decided and where it is unsure.

use serde::Serialize;

use crate::model::{Document, PageKind, Rect};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    pub pages: usize,
    pub regions: usize,
    pub absorbed_blocks: u32,
    pub pages_without_regions: Vec<u32>,
    pub flags: Vec<Flag>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Flag {
    pub page: u32,
    pub kind: FlagKind,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FlagKind {
    /// The page produced systems but the region step dropped all of them.
    ZeroRegions,
    /// A system that needs more deskew than a crop can hide.
    AngleSpread,
    /// A surviving text block whose centre sits inside a region.
    TextInsideRegion,
    /// A surviving text block that a region edge cuts through.
    RegionClipsBlock,
    /// A region whose height/width ratio is implausible for a staff.
    RegionAspectOutlier,
    /// A scanned page that Phase 1 records and does not process.
    ScannedSkipped,
}

pub fn summary(doc: &Document) -> Report {
    let mut flags = Vec::new();
    let mut pages_without_regions = Vec::new();

    for page in &doc.pages {
        if page.kind == PageKind::Scanned && page.text.is_empty() && page.regions.is_empty() {
            flags.push(Flag {
                page: page.index,
                kind: FlagKind::ScannedSkipped,
                detail: "scanned page with no text and no regions".to_owned(),
            });
        }

        if page.regions.is_empty() {
            if !page.systems.is_empty() {
                flags.push(Flag {
                    page: page.index,
                    kind: FlagKind::ZeroRegions,
                    detail: format!("{} systems but no regions", page.systems.len()),
                });
            }
            pages_without_regions.push(page.index);
        }

        for system in &page.systems {
            if system.angle_deg.abs() > 1.0 {
                flags.push(Flag {
                    page: page.index,
                    kind: FlagKind::AngleSpread,
                    detail: format!("system angle {:.2}°", system.angle_deg),
                });
            }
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
                        flags.push(Flag {
                            page: page.index,
                            kind: FlagKind::TextInsideRegion,
                            detail: format!("region {} contains surviving text", region.id),
                        });
                    }
                } else if !clips_block {
                    clips_block = true;
                    flags.push(Flag {
                        page: page.index,
                        kind: FlagKind::RegionClipsBlock,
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
                flags.push(Flag {
                    page: page.index,
                    kind: FlagKind::RegionAspectOutlier,
                    detail: format!("region {} ratio {ratio:.3}", region.id),
                });
            }
        }
    }

    Report {
        pages: doc.pages.len(),
        regions: doc.pages.iter().map(|p| p.regions.len()).sum(),
        absorbed_blocks: doc.pages.iter().map(|p| p.absorbed_blocks).sum(),
        pages_without_regions,
        flags,
    }
}

/// Area overlap. Shared borders count as clear: a crop that ends where a line
/// starts does not cut it.
fn overlaps_area(a: &Rect, b: &Rect) -> bool {
    a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1
}
