//! Vector vs scanned classification, decided per page.
//!
//! Phase 1 only processes `Vector` pages; a `Scanned` page is recorded and
//! flagged so the report never hides it.

use anyhow::Result;

use crate::model::PageKind;
use crate::pdf::PdfDoc;

/// Evidence collected before deciding. `private_use_ratio` does not take part in
/// the decision; it is the proof that a music font is present, and it is worth
/// keeping in the report.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageProbe {
    pub image_cover: f32,
    pub char_count: usize,
    pub private_use_ratio: f32,
}

pub fn classify(probe: &PageProbe) -> PageKind {
    if probe.image_cover >= 0.85 {
        PageKind::Scanned
    } else {
        PageKind::Vector
    }
}

pub fn probe(pdf: &PdfDoc, page_index: usize) -> Result<PageProbe> {
    let page = pdf.page(page_index)?;
    let words = page.words()?;

    let mut char_count = 0;
    let mut private_use = 0;
    for word in &words {
        for ch in word.text.chars() {
            char_count += 1;
            if ('\u{E000}'..='\u{F8FF}').contains(&ch) {
                private_use += 1;
            }
        }
    }

    Ok(PageProbe {
        image_cover: page.image_cover()?,
        char_count,
        private_use_ratio: if char_count == 0 {
            0.0
        } else {
            private_use as f32 / char_count as f32
        },
    })
}
