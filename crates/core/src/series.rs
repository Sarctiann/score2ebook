//! Series metadata for slices ("tomos") of a larger project.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeriesInfo {
    /// Deterministic for new series: `s2e-<first 16 hex of source sha256>`;
    /// copied from the previous slice/project when present.
    pub id: String,
    /// 1-based slice number ("tomo 1" is index 1).
    pub index: u32,
    /// Total slices when a complete split was planned; null for a progressive
    /// `--count` slice whose later cuts may change.
    pub total: Option<u32>,
    /// File name of the source bundle or PDF this series was split from.
    pub parent_bundle: String,
    /// File name of the immediately previous slice, when generated with
    /// `--previous` or in a multi-slice split.
    pub previous_bundle: Option<String>,
    pub source: SeriesSource,
    /// Inclusive zero-based physical PDF page range carried by this slice.
    pub first_page: u32,
    pub last_page: u32,
    /// Pages of this slice repeated from the previous slice, if any.
    pub overlap_previous: Option<PageRange>,
    /// Pages of this slice that must be repeated at the start of the next
    /// slice, if any.
    pub overlap_next: Option<PageRange>,
    pub trailing_section: Option<TrailingSection>,
    /// BCP-47 content language of this slice. For a translated slice this is
    /// the target language and equals `settings.language`.
    pub language: String,
    /// Unix epoch milliseconds (same convention as `SessionEntry.started_at`).
    pub created_at: u64,
    pub updated_at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeriesSource {
    /// Lowercase hex SHA-256 of `source.pdf` bytes.
    pub sha256: String,
    pub byte_size: u64,
    /// Physical pages in the source PDF, not only selected/project pages.
    pub total_pages: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageRange {
    pub first_page: u32,
    pub last_page: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrailingSection {
    /// Zero-based physical page where the last section of the slice started.
    pub page: u32,
    /// Chapter/section title when known (`Document.chapters` or heading).
    pub title: Option<String>,
    /// True when the slice ends inside this section and more pages of it
    /// follow in the source document.
    pub incomplete: bool,
}

/// Lowercase hex SHA-256 of the bytes.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;

    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        write!(&mut out, "{byte:02x}").expect("writing to a String cannot fail");
    }
    out
}

/// Deterministic series identifier: `s2e-` plus the first 16 hex characters.
pub fn series_id_for(sha256: &str) -> String {
    let prefix: String = sha256.chars().take(16).collect();
    format!("s2e-{prefix}")
}
