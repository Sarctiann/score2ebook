//! Series metadata for slices ("tomos") of a larger project, plus the
//! progressive slice planner and splitter.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::chapters;
use crate::model::{ChapterMark, Document, Page};
use crate::project::{DetectionMode, Project, PROJECT_VERSION};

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

/// Options for planning and splitting a project.
#[derive(Debug, Clone, Default)]
pub struct SplitOptions {
    pub pages_per_slice: u32,
    pub count: Option<u32>,
    pub start_page: Option<u32>,
    pub previous: Option<(Vec<u8>, Project)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SlicePlan {
    pub index: u32,
    pub first_page: u32,
    pub last_page: u32,
    pub overlap_previous: Option<PageRange>,
    pub overlap_next: Option<PageRange>,
    pub trailing_section: Option<TrailingSection>,
}

#[derive(Debug, Clone)]
pub struct SplitSlice {
    pub series: SeriesInfo,
    pub project: Project,
}

/// The file name convention for a generated slice bundle.
pub fn slice_file_name(parent_bundle: &str, index: u32) -> String {
    let stem = Path::new(parent_bundle)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("book");
    format!("{stem}-slice-{index:02}.S2E")
}

fn source_file_name(source: &str) -> String {
    Path::new(source)
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| "source.pdf".to_owned())
}

fn derived_marks(doc: &Document, mode: DetectionMode) -> Vec<ChapterMark> {
    let mut marks = if !doc.chapters.is_empty() {
        doc.chapters.clone()
    } else if mode == DetectionMode::Book {
        chapters::book_marks(&doc.pages)
    } else {
        let legacy = chapters::legacy_marks(doc);
        if legacy.is_empty() {
            chapters::book_marks(&doc.pages)
        } else {
            legacy
        }
    };
    marks.sort_by_key(|mark| mark.page);
    marks
}

/// Section starts inside `[first, last]`, with the slice's first page as an
/// implicit fallback start when no mark exists at or before it.
pub fn section_starts(doc: &Document, first: u32, last: u32) -> Vec<ChapterMark> {
    section_starts_for_mode(doc, first, last, DetectionMode::Auto)
}

fn section_starts_for_mode(
    doc: &Document,
    first: u32,
    last: u32,
    mode: DetectionMode,
) -> Vec<ChapterMark> {
    let all = derived_marks(doc, mode);
    let has_mark_at_or_before = all.iter().any(|mark| mark.page <= first);
    let mut marks: Vec<ChapterMark> = all
        .into_iter()
        .filter(|mark| mark.page >= first && mark.page <= last)
        .collect();
    if !has_mark_at_or_before {
        marks.push(ChapterMark {
            page: first,
            title: String::new(),
        });
    }
    marks.sort_by_key(|mark| mark.page);
    marks
}

fn title_option(title: &str) -> Option<String> {
    (!title.trim().is_empty()).then(|| title.to_owned())
}

fn title_at(marks: &[ChapterMark], page: u32) -> Option<String> {
    marks
        .iter()
        .find(|mark| mark.page == page)
        .and_then(|mark| title_option(&mark.title))
}

fn trailing_section(
    marks: &[ChapterMark],
    start: u32,
    last_page: u32,
    incomplete: bool,
) -> TrailingSection {
    match marks
        .iter()
        .filter(|mark| mark.page >= start && mark.page <= last_page)
        .max_by_key(|mark| mark.page)
    {
        Some(mark) => TrailingSection {
            page: mark.page,
            title: title_option(&mark.title),
            incomplete,
        },
        None => TrailingSection {
            page: start,
            title: None,
            incomplete,
        },
    }
}

/// Plans progressive, section-aware slices without touching the pages.
pub fn plan_slices(
    doc: &Document,
    total_pages: u32,
    options: &SplitOptions,
    now_ms: u64,
) -> Result<Vec<SlicePlan>> {
    plan_slices_for_mode(doc, total_pages, options, now_ms, DetectionMode::Auto)
}

fn plan_slices_for_mode(
    doc: &Document,
    _total_pages: u32,
    options: &SplitOptions,
    _now_ms: u64,
    mode: DetectionMode,
) -> Result<Vec<SlicePlan>> {
    if options.pages_per_slice == 0 {
        bail!("pages_per_slice must be at least 1");
    }
    if options.count == Some(0) {
        bail!("count must be at least 1");
    }
    if options.previous.is_some() && options.start_page.is_some() {
        bail!("start_page cannot be combined with previous");
    }

    let Some(first_available) = doc.pages.iter().map(|page| page.index).min() else {
        return Ok(Vec::new());
    };
    let last_doc_page = doc
        .pages
        .iter()
        .map(|page| page.index)
        .max()
        .expect("non-empty pages checked above");

    let mut index = 1u32;
    let mut start = first_available;
    let mut pending_overlap: Option<PageRange> = None;

    if let Some((_pdf, previous)) = &options.previous {
        let Some(previous_series) = &previous.series else {
            bail!("previous slice is not a slice bundle (no series metadata)");
        };
        index = previous_series.index.saturating_add(1);
        start = previous_series
            .overlap_next
            .map(|range| range.first_page)
            .unwrap_or_else(|| previous_series.last_page.saturating_add(1));
        pending_overlap = previous_series.overlap_next;
    } else if let Some(requested) = options.start_page {
        if requested > last_doc_page || requested < first_available {
            bail!(
                "start page {requested} is outside the document pages {first_available}..={last_doc_page}"
            );
        }
        start = requested;
    }

    let n = options.pages_per_slice;
    let mut plans: Vec<SlicePlan> = Vec::new();

    while start <= last_doc_page {
        if options
            .count
            .is_some_and(|count| plans.len() >= count as usize)
        {
            break;
        }

        let overlap_previous = pending_overlap;
        let is_completion =
            overlap_previous.is_some_and(|range| range.first_page == start);
        let starts = section_starts_for_mode(doc, start, last_doc_page, mode);

        let (last_page, next_start, overlap_next, trailing) = if is_completion {
            let next_section = starts
                .iter()
                .filter(|mark| mark.page > start)
                .map(|mark| mark.page)
                .min()
                .unwrap_or_else(|| last_doc_page.saturating_add(1));
            let last_page = next_section.saturating_sub(1).min(last_doc_page);
            (
                last_page,
                next_section,
                None,
                TrailingSection {
                    page: start,
                    title: title_at(&starts, start),
                    incomplete: false,
                },
            )
        } else if last_doc_page - start + 1 <= n {
            (
                last_doc_page,
                last_doc_page.saturating_add(1),
                None,
                trailing_section(&starts, start, last_doc_page, false),
            )
        } else {
            let budget_end = start.saturating_add(n);
            // A section start too close to the slice start would collapse the
            // slice to a handful of pages. Ignore such early cuts; the budget
            // fallback records the section as trailing and overlaps it instead.
            let min_cut_pages = (n / 2).max(2).min(n);
            let candidate = starts
                .iter()
                .filter(|mark| {
                    mark.page >= start.saturating_add(min_cut_pages) && mark.page <= budget_end
                })
                .map(|mark| mark.page)
                .max();
            if let Some(section_start) = candidate {
                let last_page = section_start - 1;
                (
                    last_page,
                    section_start,
                    None,
                    trailing_section(&starts, start, last_page, false),
                )
            } else {
                let last_page = start + n - 1;
                let t = trailing_section(&starts, start, last_page, true);
                let overlap = PageRange {
                    first_page: t.page,
                    last_page,
                };
                (last_page, t.page, Some(overlap), t)
            }
        };

        if last_page < start {
            bail!("split did not advance past page {start}");
        }
        if let Some(previous_plan) = plans.last() {
            if last_page <= previous_plan.last_page {
                bail!("split did not advance past page {}", previous_plan.last_page);
            }
        }

        plans.push(SlicePlan {
            index,
            first_page: start,
            last_page,
            overlap_previous,
            overlap_next,
            trailing_section: Some(trailing),
        });

        if last_page >= last_doc_page {
            break;
        }
        pending_overlap = overlap_next;
        start = next_start;
        index = index.saturating_add(1);
    }

    Ok(plans)
}

/// Splits a project into slices using the source PDF bytes for identity.
pub fn split_project(
    pdf: &[u8],
    project: &Project,
    options: &SplitOptions,
    now_ms: u64,
) -> Result<Vec<SplitSlice>> {
    split_project_with_names(pdf, project, options, None, None, None, now_ms)
}

/// Splits a project with explicit caller-known bundle names and PDF page
/// count, so the CLI/API can record the actual input file name, previous slice
/// file name and physical page count.
pub fn split_project_with_names(
    pdf: &[u8],
    project: &Project,
    options: &SplitOptions,
    parent_bundle: Option<&str>,
    previous_bundle: Option<&str>,
    total_pages: Option<u32>,
    now_ms: u64,
) -> Result<Vec<SplitSlice>> {
    if let Some(series) = &project.series {
        let source = if project.doc.source.trim().is_empty() {
            "project"
        } else {
            project.doc.source.as_str()
        };
        bail!(
            "{source} is already a slice of series {}; merge it into a plain project before splitting again",
            series.id
        );
    }
    if options.pages_per_slice == 0 {
        bail!("pages_per_slice must be at least 1");
    }
    if options.count == Some(0) {
        bail!("count must be at least 1");
    }
    if options.previous.is_some() && options.start_page.is_some() {
        bail!("start_page cannot be combined with previous");
    }

    let sha256 = sha256_hex(pdf);
    let byte_size = pdf.len() as u64;
    let mut series_id = series_id_for(&sha256);
    let mut parent = parent_bundle
        .map(str::to_owned)
        .unwrap_or_else(|| source_file_name(&project.doc.source));
    let mut created_at = now_ms;
    let mut explicit_previous = previous_bundle.map(str::to_owned);

    if let Some((_previous_pdf, previous)) = &options.previous {
        let Some(previous_series) = &previous.series else {
            bail!("previous slice is not a slice bundle (no series metadata)");
        };
        if previous_series.source.sha256 != sha256 {
            bail!(
                "previous source PDF does not match the input (sha256 {} vs {})",
                previous_series.source.sha256,
                sha256
            );
        }
        let expected_id = series_id_for(&sha256);
        if previous_series.id != expected_id {
            bail!(
                "previous slice belongs to series {}, expected {}",
                previous_series.id,
                expected_id
            );
        }
        series_id = previous_series.id.clone();
        parent = previous_series.parent_bundle.clone();
        created_at = previous_series.created_at;
        if explicit_previous.is_none() {
            explicit_previous = Some(slice_file_name(&parent, previous_series.index));
        }
    }

    let last_doc_page = project
        .doc
        .pages
        .iter()
        .map(|page| page.index)
        .max()
        .unwrap_or(0);
    let total_pages = total_pages
        .unwrap_or_else(|| last_doc_page.saturating_add(1));
    let mode = project.settings.detection_mode;
    let plans = plan_slices_for_mode(&project.doc, total_pages, options, now_ms, mode)?;
    if plans.is_empty() {
        return Ok(Vec::new());
    }

    let complete = plans
        .last()
        .is_some_and(|plan| plan.last_page >= last_doc_page);
    let total = complete.then(|| plans.last().map(|plan| plan.index)).flatten();
    let first_plan_index = plans[0].index;
    let language = project
        .translation
        .as_ref()
        .map(|translation| translation.target_language.clone())
        .unwrap_or_else(|| project.settings.language.clone());
    let derived = derived_marks(&project.doc, mode);

    let mut slices = Vec::with_capacity(plans.len());
    for plan in plans {
        let series = SeriesInfo {
            id: series_id.clone(),
            index: plan.index,
            total,
            parent_bundle: parent.clone(),
            previous_bundle: if plan.index == 1 {
                None
            } else if plan.index == first_plan_index && explicit_previous.is_some() {
                explicit_previous.clone()
            } else {
                Some(slice_file_name(&parent, plan.index - 1))
            },
            source: SeriesSource {
                sha256: sha256.clone(),
                byte_size,
                total_pages,
            },
            first_page: plan.first_page,
            last_page: plan.last_page,
            overlap_previous: plan.overlap_previous,
            overlap_next: plan.overlap_next,
            trailing_section: plan.trailing_section,
            language: language.clone(),
            created_at,
            updated_at: now_ms,
        };

        let mut pages: Vec<Page> = project
            .doc
            .pages
            .iter()
            .filter(|page| page.index >= plan.first_page && page.index <= plan.last_page)
            .cloned()
            .collect();
        pages.sort_by_key(|page| page.index);

        let mut chapters: Vec<ChapterMark> = project
            .doc
            .chapters
            .iter()
            .filter(|mark| mark.page >= plan.first_page && mark.page <= plan.last_page)
            .cloned()
            .collect();
        chapters.sort_by_key(|mark| mark.page);
        if !chapters.iter().any(|mark| mark.page == plan.first_page) {
            if let Some(mark) = derived
                .iter()
                .find(|mark| mark.page == plan.first_page)
                .filter(|mark| !mark.title.trim().is_empty())
            {
                chapters.push(mark.clone());
                chapters.sort_by_key(|mark| mark.page);
            }
        }

        let slice_project = Project {
            version: PROJECT_VERSION,
            doc: Document {
                source: project.doc.source.clone(),
                meta: project.doc.meta.clone(),
                pages,
                chapters,
            },
            settings: project.settings.clone(),
            ui: project.ui.clone(),
            series: Some(series.clone()),
            translation: project.translation.clone(),
        };
        slices.push(SplitSlice {
            series,
            project: slice_project,
        });
    }

    Ok(slices)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeConflict {
    Error,
    First,
    Last,
}

impl Default for MergeConflict {
    fn default() -> Self {
        Self::Error
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MergeOptions {
    pub force: bool,
    pub on_conflict: MergeConflict,
}

#[derive(Debug, Clone)]
pub struct MergeOutcome {
    pub pdf: Vec<u8>,
    pub project: Project,
    pub warnings: Vec<String>,
}

struct MergeInput {
    pdf: Vec<u8>,
    project: Project,
    file: String,
}

/// Merges ordered slices into one plain project, deduplicating overlaps with
/// an explicit conflict policy and verifying the source PDF identity.
pub fn merge_slices(
    inputs: Vec<(Vec<u8>, Project)>,
    files: &[String],
    options: &MergeOptions,
    now_ms: u64,
) -> Result<MergeOutcome> {
    if inputs.is_empty() {
        bail!("at least one slice is required");
    }

    let mut entries: Vec<MergeInput> = inputs
        .into_iter()
        .enumerate()
        .map(|(index, (pdf, project))| MergeInput {
            pdf,
            project,
            file: files
                .get(index)
                .cloned()
                .filter(|file| !file.is_empty())
                .unwrap_or_else(|| format!("slice {}", index + 1)),
        })
        .collect();

    // Rule 1: every input is a slice.
    for entry in &entries {
        if entry.project.series.is_none() {
            bail!(
                "{} is not a slice bundle (no series metadata); merge expects bundles created by s2e split",
                entry.file
            );
        }
    }

    // Rule 2: same series, language and translation state.
    let first_series = entries[0].project.series.as_ref().unwrap();
    let first_id = first_series.id.clone();
    let first_series_language = first_series.language.clone();
    let first_settings_language = entries[0].project.settings.language.clone();
    let first_translated = entries[0].project.translation.is_some();
    let first_source_language = entries[0]
        .project
        .translation
        .as_ref()
        .map(|translation| translation.source_language.clone());
    let first_target_language = entries[0]
        .project
        .translation
        .as_ref()
        .map(|translation| translation.target_language.clone());

    for entry in entries.iter().skip(1) {
        let series = entry.project.series.as_ref().unwrap();
        if series.id != first_id {
            bail!(
                "slices belong to different series ({first_id} and {})",
                series.id
            );
        }
        if series.language != first_series_language
            || entry.project.settings.language != first_settings_language
        {
            let (a, b) = if series.language != first_series_language {
                (&first_series_language, &series.language)
            } else {
                (
                    &first_settings_language,
                    &entry.project.settings.language,
                )
            };
            bail!("slices have different languages ({a} and {b})");
        }
        let translated = entry.project.translation.is_some();
        if translated != first_translated {
            bail!("cannot merge translated and untranslated slices");
        }
        if let Some(translation) = &entry.project.translation {
            if Some(&translation.source_language) != first_source_language.as_ref() {
                bail!(
                    "slices have different translation source languages ({} and {})",
                    first_source_language.as_deref().unwrap_or(""),
                    translation.source_language
                );
            }
            if Some(&translation.target_language) != first_target_language.as_ref() {
                bail!(
                    "slices have different translation target languages ({} and {})",
                    first_target_language.as_deref().unwrap_or(""),
                    translation.target_language
                );
            }
        }
    }

    // Rule 3: order by slice index and check duplicates/gaps.
    entries.sort_by_key(|entry| {
        let series = entry.project.series.as_ref().unwrap();
        (series.index, series.first_page)
    });
    for pair in entries.windows(2) {
        let previous = pair[0].project.series.as_ref().unwrap();
        let next = pair[1].project.series.as_ref().unwrap();
        if previous.index == next.index {
            bail!("duplicate slice index {} in {}", next.index, pair[1].file);
        }
    }
    for pair in entries.windows(2) {
        let previous = pair[0].project.series.as_ref().unwrap();
        let next = pair[1].project.series.as_ref().unwrap();
        if next.first_page > previous.last_page.saturating_add(1) {
            bail!(
                "slices leave a gap between pages {} and {}",
                previous.last_page,
                next.first_page
            );
        }
    }

    // Rule 4: source PDF identity check.
    let first_pdf = entries[0].pdf.clone();
    let first_sha = sha256_hex(&first_pdf);
    let mut warnings = Vec::new();
    for entry in entries.iter().skip(1) {
        let sha = sha256_hex(&entry.pdf);
        if sha != first_sha {
            warnings.push(format!(
                "warning: source PDF differs between {} (sha256 {}) and {} (sha256 {})",
                entries[0].file, first_sha, entry.file, sha
            ));
        }
    }
    if !warnings.is_empty() && !options.force {
        bail!(
            "{}\nsource PDF mismatch; pass --force to merge with the first slice PDF",
            warnings.join("\n")
        );
    }

    let first_total_pages = entries[0]
        .project
        .series
        .as_ref()
        .unwrap()
        .source
        .total_pages;
    let last_series_page = entries
        .iter()
        .map(|entry| entry.project.series.as_ref().unwrap().last_page)
        .max()
        .unwrap_or(0);
    if first_total_pages == 0 || last_series_page >= first_total_pages {
        bail!(
            "source PDF cannot cover page {} (total pages {first_total_pages})",
            last_series_page
        );
    }

    // Rule 5: page dedup and overlap conflict policy.
    let mut pages: BTreeMap<u32, (Page, u32)> = BTreeMap::new();
    for entry in &entries {
        let slice_index = entry.project.series.as_ref().unwrap().index;
        for page in &entry.project.doc.pages {
            if page.index >= first_total_pages {
                bail!(
                    "source PDF cannot cover page {} (total pages {first_total_pages})",
                    page.index
                );
            }
            match pages.get_mut(&page.index) {
                None => {
                    pages.insert(page.index, (page.clone(), slice_index));
                }
                Some(existing) => {
                    if existing.0 == *page {
                        continue;
                    }
                    match options.on_conflict {
                        MergeConflict::Error => {
                            bail!(
                                "overlapping page {} differs between slice {} and slice {}; pass --on-conflict first or --on-conflict last to choose",
                                page.index,
                                existing.1,
                                slice_index
                            );
                        }
                        MergeConflict::First => {
                            warnings.push(format!(
                                "warning: overlap conflict on page {}: keeping slice {} copy",
                                page.index, existing.1
                            ));
                        }
                        MergeConflict::Last => {
                            warnings.push(format!(
                                "warning: overlap conflict on page {}: keeping slice {} copy",
                                page.index, slice_index
                            ));
                            *existing = (page.clone(), slice_index);
                        }
                    }
                }
            }
        }
    }

    // Rule 6: chapters union with the same conflict policy.
    let mut chapters: BTreeMap<u32, (ChapterMark, u32)> = BTreeMap::new();
    for entry in &entries {
        let slice_index = entry.project.series.as_ref().unwrap().index;
        for mark in &entry.project.doc.chapters {
            if !pages.contains_key(&mark.page) {
                continue;
            }
            match chapters.get_mut(&mark.page) {
                None => {
                    chapters.insert(mark.page, (mark.clone(), slice_index));
                }
                Some(existing) => {
                    if existing.0.title == mark.title {
                        continue;
                    }
                    match options.on_conflict {
                        MergeConflict::Error => {
                            bail!(
                                "chapter mark on page {} differs between slice {} and slice {}",
                                mark.page,
                                existing.1,
                                slice_index
                            );
                        }
                        MergeConflict::First => {
                            warnings.push(format!(
                                "warning: chapter mark conflict on page {}: keeping slice {} copy",
                                mark.page, existing.1
                            ));
                        }
                        MergeConflict::Last => {
                            warnings.push(format!(
                                "warning: chapter mark conflict on page {}: keeping slice {} copy",
                                mark.page, slice_index
                            ));
                            *existing = (mark.clone(), slice_index);
                        }
                    }
                }
            }
        }
    }

    let first = &entries[0];
    let first_index = first.project.series.as_ref().unwrap().index;
    for entry in entries.iter().skip(1) {
        let slice_index = entry.project.series.as_ref().unwrap().index;
        if entry.project.settings != first.project.settings {
            warnings.push(format!(
                "warning: slice {slice_index} settings differ; keeping slice {first_index} settings"
            ));
        }
        if entry.project.ui != first.project.ui {
            warnings.push(format!(
                "warning: slice {slice_index} ui differ; keeping slice {first_index} ui"
            ));
        }
    }

    // Rule 7: translation state.
    let translation = first
        .project
        .translation
        .clone()
        .map(|mut translation| {
            translation.updated_at = now_ms;
            translation
        });

    let project = Project {
        version: PROJECT_VERSION,
        doc: Document {
            source: first.project.doc.source.clone(),
            meta: first.project.doc.meta.clone(),
            pages: pages.into_values().map(|(page, _)| page).collect(),
            chapters: chapters.into_values().map(|(mark, _)| mark).collect(),
        },
        settings: first.project.settings.clone(),
        ui: first.project.ui.clone(),
        series: None,
        translation,
    };

    Ok(MergeOutcome {
        pdf: first_pdf,
        project,
        warnings,
    })
}
