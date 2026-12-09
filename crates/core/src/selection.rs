//! Which physical pages of the PDF to process.

use anyhow::{bail, Result};

/// A set of 1-based page numbers, stored as inclusive ranges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageSelection {
    ranges: Vec<(u32, u32)>,
}

impl PageSelection {
    /// Parses `1-10`, `12,40,45-48` or `100-`. Pages are 1-based and refer to
    /// physical PDF order.
    pub fn parse(spec: &str) -> Result<Self> {
        let spec = spec.trim();
        if spec.is_empty() {
            bail!("--pages is empty");
        }

        let mut ranges = Vec::new();
        for token in spec.split(',') {
            let token = token.trim();
            if token.is_empty() {
                bail!("--pages has an empty token");
            }

            let (start, end) = match token.split_once('-') {
                Some((start, end)) => {
                    let start = parse_page(start, token)?;
                    let end = if end.trim().is_empty() {
                        u32::MAX
                    } else {
                        parse_page(end, token)?
                    };
                    if end < start {
                        bail!("--pages range {token} is reversed");
                    }
                    (start, end)
                }
                None => {
                    let page = parse_page(token, token)?;
                    (page, page)
                }
            };
            ranges.push((start, end));
        }

        Ok(Self { ranges })
    }

    /// Builds a selection from zero-based page indices, merging consecutive
    /// ones into ranges.
    pub fn from_indices(indices: &[u32]) -> Self {
        let mut pages: Vec<u32> = indices.iter().copied().collect();
        pages.sort_unstable();
        pages.dedup();
        let mut ranges: Vec<(u32, u32)> = Vec::new();
        for page in pages {
            match ranges.last_mut() {
                Some(last) if page == last.1 + 1 => last.1 = page,
                _ => ranges.push((page, page)),
            }
        }
        Self {
            ranges: ranges
                .into_iter()
                .map(|(start, end)| (start + 1, end + 1))
                .collect(),
        }
    }

    /// `index` is the zero-based `Page.index`.
    pub fn contains(&self, index: u32) -> bool {
        let page = index.saturating_add(1);
        self.ranges
            .iter()
            .any(|&(start, end)| page >= start && page <= end)
    }

    /// Rejects a selection that names pages the document does not have.
    pub fn validate(&self, page_count: u32) -> Result<()> {
        for &(start, end) in &self.ranges {
            if start > page_count {
                bail!("--pages requests page {start}, but the PDF has {page_count} pages");
            }
            if end != u32::MAX && end > page_count {
                bail!("--pages requests page {end}, but the PDF has {page_count} pages");
            }
        }
        Ok(())
    }
}

fn parse_page(text: &str, token: &str) -> Result<u32> {
    let page: u32 = text
        .trim()
        .parse()
        .map_err(|_| anyhow::anyhow!("--pages token {token:?} is not a page number"))?;
    if page == 0 {
        bail!("--pages token {token:?} starts at page 0; pages are 1-based");
    }
    Ok(page)
}
