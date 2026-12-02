//! Report: what the pipeline decided and where it is unsure.

use serde::Serialize;

use crate::model::{Document, PageKind};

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
    /// A region that still intersects surviving text.
    RegionOverlapsText,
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

        for region in &page.regions {
            if let Some(block) = page.text.iter().find(|b| region.rect.intersects(&b.rect)) {
                flags.push(Flag {
                    page: page.index,
                    kind: FlagKind::RegionOverlapsText,
                    detail: format!("region {} overlaps {:?}", region.id, block.text),
                });
            }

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
