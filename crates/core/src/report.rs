//! Report: what the pipeline decided and where it is unsure.

use serde::Serialize;

use crate::model::{Document, FindingKind, ReviewStatus};

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Report {
    pub pages: usize,
    pub regions: usize,
    pub absorbed_blocks: u32,
    pub pages_without_regions: Vec<u32>,
    pub unresolved_pages: Vec<u32>,
    pub flags: Vec<Flag>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Flag {
    pub page: u32,
    pub kind: FindingKind,
    pub detail: String,
}

pub fn summary(doc: &Document) -> Report {
    let mut flags = Vec::new();
    let mut pages_without_regions = Vec::new();
    let mut unresolved_pages = Vec::new();

    for page in &doc.pages {
        if page.regions.is_empty() {
            pages_without_regions.push(page.index);
        }
        if !page.findings.is_empty() && page.review != ReviewStatus::Resolved {
            unresolved_pages.push(page.index);
        }
        for finding in &page.findings {
            flags.push(Flag {
                page: page.index,
                kind: finding.kind,
                detail: finding.detail.clone(),
            });
        }
    }

    Report {
        pages: doc.pages.len(),
        regions: doc.pages.iter().map(|p| p.regions.len()).sum(),
        absorbed_blocks: doc.pages.iter().map(|p| p.absorbed_blocks).sum(),
        pages_without_regions,
        unresolved_pages,
        flags,
    }
}
