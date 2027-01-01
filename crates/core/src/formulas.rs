//! Book-mode formula segmentation over transient styled words.
//!
//! Formulas stay image regions: detection only decides which word runs belong
//! to a display or inline expression, removes them from the prose stream and
//! keeps the extracted words in `absorbed` for audit. No LaTeX is generated.

use crate::model::{BlockKind, MathInfo, Rect, Region, RegionKind, RegionSource, TextBlock};
use crate::pdf::Word;

/// All tuning constants for formula segmentation, kept in one place so they
/// can be validated against real books without hunting through the module.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormulaThresholds {
    /// Math-symbol density for a display line without a math font.
    pub display_symbol_density: f32,
    /// Math-symbol density for an inline run without font/baseline evidence.
    pub inline_symbol_density: f32,
    /// Ordinary lowercase prose words allowed inside an inline run.
    pub max_inline_prose_words: usize,
    /// Padding around a display formula rect in points.
    pub display_pad_pt: f32,
    /// Padding around an inline formula rect in points.
    pub inline_pad_pt: f32,
    /// Body leading multiplier used for line gaps.
    pub body_leading_factor: f32,
    /// Maximum gap between stacked display lines, in body leadings.
    pub display_line_gap_factor: f32,
    /// Minimum gap from surrounding prose, in body leadings.
    pub separation_gap_factor: f32,
    /// Indentation from the column edge, in body font sizes.
    pub display_indent_factor: f32,
    /// Fraction of the column width a centered line must be narrower than.
    pub display_centered_max_width: f32,
    /// Centering tolerance as a fraction of the page width.
    pub display_center_tolerance: f32,
    /// Baseline difference threshold as a fraction of font size.
    pub baseline_shift_factor: f32,
    /// Consecutive ordinary lowercase words that make a line prose.
    pub sentence_prose_run: usize,
}

impl Default for FormulaThresholds {
    fn default() -> Self {
        Self {
            display_symbol_density: 0.30,
            inline_symbol_density: 0.50,
            max_inline_prose_words: 2,
            display_pad_pt: 2.0,
            inline_pad_pt: 1.0,
            body_leading_factor: 1.2,
            display_line_gap_factor: 1.5,
            separation_gap_factor: 1.5,
            display_indent_factor: 2.0,
            display_centered_max_width: 0.85,
            display_center_tolerance: 0.08,
            baseline_shift_factor: 0.25,
            sentence_prose_run: 4,
        }
    }
}

/// One detected formula segment, display or inline.
#[derive(Debug, Clone, PartialEq)]
pub struct FormulaSegment {
    pub rect: Rect,
    pub display: bool,
    pub absorbed: Vec<TextBlock>,
}

/// Result of formula segmentation: prose words that remain and the formulas
/// carved out of the word stream.
#[derive(Debug, Clone, PartialEq)]
pub struct FormulaDetection {
    pub remaining_words: Vec<Word>,
    pub formulas: Vec<FormulaSegment>,
}

/// Segments display and inline formulas on a vector book page. Words whose
/// centre falls inside a code rect are never considered.
pub fn detect_formulas(
    words: &[Word],
    page_size: (f32, f32),
    body_font_size: f32,
    code_rects: &[Rect],
) -> FormulaDetection {
    let thresholds = FormulaThresholds::default();
    let body_size = if body_font_size > 0.0 {
        body_font_size
    } else {
        10.0
    };
    let body_leading = body_size * thresholds.body_leading_factor;

    let excluded: Vec<bool> = words
        .iter()
        .map(|word| {
            let (cx, cy) = word.rect.centre();
            code_rects
                .iter()
                .any(|rect| cx >= rect.x0 && cx <= rect.x1 && cy >= rect.y0 && cy <= rect.y1)
        })
        .collect();

    let lines = group_lines(words, &excluded);
    let column_edges = column_edges(words, &lines);
    let mut removed = vec![false; words.len()];
    let mut segments: Vec<FormulaSegment> = Vec::new();

    let line_metrics: Vec<LineMetrics> = lines
        .iter()
        .map(|line| line_metrics(line, words, &thresholds, body_size))
        .collect();
    let mut display_lines = vec![false; lines.len()];

    // Display formulas first: they may span several vertically adjacent lines.
    let mut index = 0usize;
    while index < lines.len() {
        if !display_candidate(&line_metrics[index], &thresholds) {
            index += 1;
            continue;
        }
        let mut end = index + 1;
        while end < lines.len()
            && (display_candidate(&line_metrics[end], &thresholds)
                || companion_candidate(&line_metrics[end]))
        {
            let gap = lines[end].rect.y0 - lines[end - 1].rect.y1;
            if gap > thresholds.display_line_gap_factor * body_leading {
                break;
            }
            let span = lines[index..end]
                .iter()
                .map(|line| line.rect)
                .reduce(|a, b| a.union(&b))
                .expect("candidate span is non-empty");
            let overlap = (lines[end - 1].rect.y1.min(lines[end].rect.y1)
                - lines[end - 1].rect.y0.max(lines[end].rect.y0))
                .max(0.0);
            let shortest = lines[end - 1]
                .rect
                .height()
                .min(lines[end].rect.height())
                .max(f32::EPSILON);
            let side_note = overlap / shortest >= 0.5;
            if !side_note
                && !horizontally_aligned(&lines[end - 1].rect, &lines[end].rect, body_size)
                && !horizontally_aligned(&span, &lines[end].rect, body_size)
            {
                break;
            }
            end += 1;
        }
        // Stacked fractions carry short non-signal lines (a lone numerator
        // `1`) directly above or below the candidate; align against the whole
        // candidate span once it is known.
        let mut start = index;
        while start > 0 && companion_candidate(&line_metrics[start - 1]) {
            let gap = lines[start].rect.y0 - lines[start - 1].rect.y1;
            let span = lines[start..end]
                .iter()
                .map(|line| line.rect)
                .reduce(|a, b| a.union(&b))
                .expect("candidate span is non-empty");
            if gap > thresholds.display_line_gap_factor * body_leading
                || !horizontally_aligned(&span, &lines[start - 1].rect, body_size)
            {
                break;
            }
            start -= 1;
        }
        let geometry = group_geometry(
            &lines,
            start,
            end,
            &column_edges,
            page_size,
            body_size,
            body_leading,
            &thresholds,
        );
        let tokens: Vec<usize> = lines[start..end]
            .iter()
            .flat_map(|line| line.indices.iter().copied())
            .collect();
        let metrics = group_metrics(
            &tokens,
            words,
            &line_metrics[start..end],
            &thresholds,
            body_size,
        );
        if geometry && !metrics.sentence_like && metrics.strong(&thresholds) {
            for line_index in start..end {
                display_lines[line_index] = true;
                for &token in &lines[line_index].indices {
                    removed[token] = true;
                }
            }
            let group_rect = lines[start..end]
                .iter()
                .map(|line| line.rect)
                .reduce(|a, b| a.union(&b))
                .expect("non-empty group");
            let rect = clamp_rect(
                group_rect.expand(thresholds.display_pad_pt, thresholds.display_pad_pt),
                page_size,
            );
            let absorbed = lines[start..end]
                .iter()
                .map(|line| absorbed_block(line, words))
                .collect();
            segments.push(FormulaSegment {
                rect,
                display: true,
                absorbed,
            });
        }
        index = end;
    }

    // Inline candidates live inside a single non-display line.
    for (line_index, line) in lines.iter().enumerate() {
        if display_lines[line_index] || line.indices.is_empty() {
            continue;
        }
        let metrics = &line_metrics[line_index];
        let mut local = 0usize;
        while local < line.indices.len() {
            if !metrics.tokens[local].is_math {
                local += 1;
                continue;
            }
            let mut end = local;
            let mut prose_between = 0usize;
            let mut next = local + 1;
            while next < line.indices.len() {
                let token = &metrics.tokens[next];
                if token.is_math {
                    end = next;
                    next += 1;
                    continue;
                }
                if token.is_identifier {
                    break;
                }
                if token.is_prose {
                    if prose_between >= thresholds.max_inline_prose_words {
                        break;
                    }
                    prose_between += 1;
                    next += 1;
                    continue;
                }
                next += 1;
            }
            if end == local {
                local += 1;
                continue;
            }

            let run_range = local..=end;
            let run_words: Vec<usize> = line.indices[run_range.clone()].to_vec();
            let glyphs: usize = run_words
                .iter()
                .map(|&token| glyph_count(&words[token]))
                .sum();
            let math_symbols: usize = run_words
                .iter()
                .map(|&token| math_symbol_count(&words[token]))
                .sum();
            let operators: usize = run_words
                .iter()
                .map(|&token| operator_count(&words[token]))
                .sum();
            let density = if glyphs == 0 {
                0.0
            } else {
                math_symbols as f32 / glyphs as f32
            };
            let math_font = run_words.iter().any(|&token| words[token].style.math_font);
            let shifted = run_range
                .clone()
                .any(|position| metrics.tokens[position].shifted);
            let prose_words = run_range
                .clone()
                .filter(|&position| {
                    !metrics.tokens[position].is_math
                        && is_ordinary_lowercase_word(&words[line.indices[position]].text)
                })
                .count();

            let has_signal = math_font || shifted || operators >= 2;
            let density_ok = if !math_font && !shifted {
                operators >= 2 && density >= thresholds.inline_symbol_density
            } else {
                true
            };
            let adjacent_identifier = local
                .checked_sub(1)
                .is_some_and(|before| metrics.tokens[before].is_identifier)
                || (end + 1 < metrics.tokens.len() && metrics.tokens[end + 1].is_identifier);
            let run_identifier = run_range
                .clone()
                .any(|position| metrics.tokens[position].is_identifier);
            let text = run_words
                .iter()
                .map(|&token| words[token].text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            let promoted = has_signal
                && density_ok
                && prose_words <= thresholds.max_inline_prose_words
                && !adjacent_identifier
                && !run_identifier
                && !text.trim().is_empty();
            if promoted {
                for &token in &run_words {
                    removed[token] = true;
                }
                let raw_rect = run_words
                    .iter()
                    .map(|&token| words[token].rect)
                    .reduce(|a, b| a.union(&b))
                    .expect("a promoted run is non-empty");
                let rect = clamp_rect(
                    raw_rect.expand(thresholds.inline_pad_pt, thresholds.inline_pad_pt),
                    page_size,
                );
                segments.push(FormulaSegment {
                    rect,
                    display: false,
                    absorbed: vec![TextBlock {
                        id: 0,
                        rect: raw_rect,
                        text,
                        kind: BlockKind::Prose,
                        translation: None,
                    }],
                });
            }
            local = end + 1;
        }
    }

    segments.sort_by(|a, b| {
        a.rect
            .y0
            .partial_cmp(&b.rect.y0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                a.rect
                    .x0
                    .partial_cmp(&b.rect.x0)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });
    let remaining_words: Vec<Word> = words
        .iter()
        .enumerate()
        .filter(|(index, _)| !removed[*index])
        .map(|(_, word)| word.clone())
        .collect();

    FormulaDetection {
        remaining_words,
        formulas: segments,
    }
}

/// Removes formula segments that sit inside a figure region: diagram labels
/// are part of the figure image, not separate formula crops. Their absorbed
/// words are returned so the audit trail keeps them.
pub(crate) fn separate_figure_formulas(
    segments: Vec<FormulaSegment>,
    figures: &[Rect],
) -> (Vec<FormulaSegment>, Vec<TextBlock>) {
    let mut kept = Vec::new();
    let mut dropped_absorbed = Vec::new();
    for segment in segments {
        let (cx, cy) = segment.rect.centre();
        let inside_figure = figures.iter().any(|rect| {
            cx >= rect.x0 && cx <= rect.x1 && cy >= rect.y0 && cy <= rect.y1
        });
        if inside_figure {
            dropped_absorbed.extend(segment.absorbed);
        } else {
            kept.push(segment);
        }
    }
    (kept, dropped_absorbed)
}

/// Regions for detected formula segments, continuing region ids from
/// `first_id`.
pub fn formula_regions(segments: &[FormulaSegment], first_id: u32) -> Vec<Region> {
    segments
        .iter()
        .enumerate()
        .map(|(index, segment)| Region {
            id: first_id + index as u32,
            kind: RegionKind::Formula,
            rect: segment.rect,
            system_ids: Vec::new(),
            caption: None,
            source: RegionSource::Auto,
            angle_deg: None,
            math: Some(MathInfo {
                display: segment.display,
                latex: None,
            }),
        })
        .collect()
}

struct Line {
    indices: Vec<usize>,
    rect: Rect,
}

struct TokenMetrics {
    is_math: bool,
    is_prose: bool,
    is_identifier: bool,
    shifted: bool,
}

struct LineMetrics {
    tokens: Vec<TokenMetrics>,
    math_symbols: usize,
    operators: usize,
    math_tokens: usize,
    prose_words: usize,
    glyphs: usize,
    digits: usize,
    math_font: bool,
    shifted_symbols: usize,
    sentence_like: bool,
}

struct GroupMetrics {
    math_symbols: usize,
    operators: usize,
    math_tokens: usize,
    prose_words: usize,
    glyphs: usize,
    math_font: bool,
    shifted: bool,
    sentence_like: bool,
}

impl GroupMetrics {
    fn density(&self) -> f32 {
        if self.glyphs == 0 {
            0.0
        } else {
            self.math_symbols as f32 / self.glyphs as f32
        }
    }

    fn strong(&self, thresholds: &FormulaThresholds) -> bool {
        let density_ok = self.math_symbols >= 1
            && self.density() >= thresholds.display_symbol_density
            && self.operators >= 1;
        let shifted_ok = self.shifted && self.math_symbols >= 2;
        let token_math_ok = self.math_tokens >= 2
            && self.operators >= 1
            && self.prose_words <= 2
            && !self.sentence_like;
        self.math_font || density_ok || shifted_ok || token_math_ok
    }
}

fn group_lines(words: &[Word], excluded: &[bool]) -> Vec<Line> {
    let included: Vec<usize> = (0..words.len()).filter(|&index| !excluded[index]).collect();
    if included.is_empty() {
        return Vec::new();
    }
    let mut heights: Vec<f32> = included
        .iter()
        .map(|&index| words[index].rect.height())
        .filter(|height| *height > 0.0)
        .collect();
    heights.sort_by(f32::total_cmp);
    let median_height = heights.get(heights.len() / 2).copied().unwrap_or(10.0);

    let mut order = included;
    order.sort_by(|&a, &b| {
        let (a_rect, b_rect) = (&words[a].rect, &words[b].rect);
        let a_center = a_rect.y0 + a_rect.height() / 2.0;
        let b_center = b_rect.y0 + b_rect.height() / 2.0;
        a_center
            .partial_cmp(&b_center)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                a_rect
                    .x0
                    .partial_cmp(&b_rect.x0)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });

    // A drop cap or display initial is much taller than the body words; keep
    // it out of row clustering so its rectangle cannot bridge two lines.
    let mut tall: Vec<Line> = Vec::new();
    let mut clusters: Vec<(Vec<usize>, Rect)> = Vec::new();
    for index in order {
        let rect = words[index].rect;
        if rect.height() > median_height * 2.0 {
            tall.push(Line {
                indices: vec![index],
                rect,
            });
            continue;
        }
        let mut best: Option<usize> = None;
        let mut best_area = -1.0_f32;
        for (position, (_, band)) in clusters.iter().enumerate() {
            if vertical_same(band, &rect) {
                let area = overlap_area(band, &rect);
                if area > best_area {
                    best_area = area;
                    best = Some(position);
                }
            }
        }
        if let Some(position) = best {
            // Keep the first word's rect as the row anchor; growing the band
            // would let adjacent staggered rows chain into one cluster.
            clusters[position].0.push(index);
        } else {
            clusters.push((vec![index], rect));
        }
    }

    let mut lines: Vec<Line> = Vec::new();
    for (mut members, _) in clusters {
        members.sort_by(|&a, &b| {
            words[a]
                .rect
                .x0
                .partial_cmp(&words[b].rect.x0)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        // Split a vertical row at column gutters, figure labels or detached
        // side notes; words on one visual line are horizontally contiguous.
        let mut start = 0usize;
        let mut band = words[members[0]].rect;
        let mut first_baseline = word_baseline(&words[members[0]]);
        let mut position = 1usize;
        while position <= members.len() {
            let split = if position == members.len() {
                true
            } else {
                let word = &words[members[position]];
                let gap = word.rect.x0 - band.x1;
                let tolerance = band.height().max(word.rect.height()).max(6.0);
                let contiguous = gap >= -tolerance && gap <= 2.0 * tolerance;
                let word_baseline = word_baseline(word);
                let same_baseline = first_baseline != 0.0
                    && word_baseline != 0.0
                    && (first_baseline - word_baseline).abs() <= 0.25;
                let equation_number =
                    same_baseline && gap >= 0.0 && gap <= 12.0 * tolerance;
                !(contiguous || equation_number)
            };
            if split {
                let indices = members[start..position].to_vec();
                let rect = indices
                    .iter()
                    .map(|&index| words[index].rect)
                    .reduce(|a, b| a.union(&b))
                    .expect("a line segment is non-empty");
                lines.push(Line { indices, rect });
                if position < members.len() {
                    start = position;
                    band = words[members[position]].rect;
                    first_baseline = word_baseline(&words[members[position]]);
                }
            } else {
                band = band.union(&words[members[position]].rect);
            }
            position += 1;
        }
    }
    lines.extend(tall);
    lines.sort_by(|a, b| {
        a.rect
            .y0
            .partial_cmp(&b.rect.y0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                a.rect
                    .x0
                    .partial_cmp(&b.rect.x0)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });
    lines
}

fn vertical_same(a: &Rect, b: &Rect) -> bool {
    let overlap = (a.y1.min(b.y1) - a.y0.max(b.y0)).max(0.0);
    let shortest = a.height().min(b.height()).max(f32::EPSILON);
    if overlap / shortest >= 0.5 {
        return true;
    }
    let a_center = a.y0 + a.height() / 2.0;
    let b_center = b.y0 + b.height() / 2.0;
    (a_center - b_center).abs() <= 0.35 * a.height().max(b.height()).max(f32::EPSILON)
}

fn overlap_area(a: &Rect, b: &Rect) -> f32 {
    let width = (a.x1.min(b.x1) - a.x0.max(b.x0)).max(0.0);
    let height = (a.y1.min(b.y1) - a.y0.max(b.y0)).max(0.0);
    width * height
}

fn column_edges(words: &[Word], lines: &[Line]) -> (f32, f32) {
    let long_lines: Vec<&Line> = lines
        .iter()
        .filter(|line| {
            line.indices
                .iter()
                .map(|&index| words[index].text.chars().count() + 1)
                .sum::<usize>()
                >= 24
        })
        .collect();
    if long_lines.is_empty() {
        return (0.0, f32::INFINITY);
    }
    let mut lefts: Vec<f32> = long_lines.iter().map(|line| line.rect.x0).collect();
    let mut rights: Vec<f32> = long_lines.iter().map(|line| line.rect.x1).collect();
    lefts.sort_by(f32::total_cmp);
    rights.sort_by(f32::total_cmp);
    // Use a robust band rather than min/max: a running header or a stray
    // caption line at the page edge must not shift the column edge.
    let inset = if long_lines.len() >= 4 {
        (long_lines.len() / 10).max(1)
    } else {
        0
    };
    let left = lefts[inset];
    let right = rights[rights.len() - 1 - inset];
    (left, right)
}

fn line_metrics(
    line: &Line,
    words: &[Word],
    thresholds: &FormulaThresholds,
    body_size: f32,
) -> LineMetrics {
    let median_baseline = median(
        &line
            .indices
            .iter()
            .map(|&index| word_baseline(&words[index]))
            .collect::<Vec<_>>(),
    );

    let mut tokens = Vec::with_capacity(line.indices.len());
    let mut math_symbols = 0usize;
    let mut operators = 0usize;
    let mut math_tokens = 0usize;
    let mut prose_words = 0usize;
    let mut glyphs = 0usize;
    let mut digits = 0usize;
    let mut math_font = false;
    let mut shifted_symbols = 0usize;
    let mut lower_run = 0usize;
    let mut max_lower_run = 0usize;

    for &index in &line.indices {
        let word = &words[index];
        let shifted = word_shifted(word, median_baseline, thresholds, body_size);
        let word_symbols = math_symbol_count(word);
        math_symbols += word_symbols;
        operators += operator_count(word);
        glyphs += glyph_count(word);
        digits += word
            .text
            .chars()
            .filter(|ch| ch.is_ascii_digit())
            .count();
        math_font |= word.style.math_font;
        if shifted {
            shifted_symbols += word_symbols.max(1);
        }
        let is_identifier = is_identifier_like(&word.text);
        let has_math = word.style.math_font || word_symbols > 0 || shifted;
        if has_math || is_identifier {
            lower_run = 0;
        } else if is_no_math_lowercase_word(&word.text) {
            lower_run += 1;
            max_lower_run = max_lower_run.max(lower_run);
        } else {
            lower_run = 0;
        }
        let is_math_token = has_math && !is_identifier;
        // A mixed numeric term such as `20k` or `1,000k` is math notation,
        // not a prose word, even though it contains a lowercase letter.
        let is_prose_token = !has_math
            && !is_identifier
            && !contains_digit(&word.text)
            && is_lowercase_prose_word(&word.text)
            && word
                .text
                .trim_matches(|ch: char| !ch.is_alphanumeric())
                .chars()
                .count()
                >= 3;
        if is_math_token {
            math_tokens += 1;
        }
        if is_prose_token {
            prose_words += 1;
        }
        tokens.push(TokenMetrics {
            is_math: is_math_token,
            is_prose: !has_math
                && !is_identifier
                && !contains_digit(&word.text)
                && is_lowercase_prose_word(&word.text)
                && word
                    .text
                    .trim_matches(|ch: char| !ch.is_alphanumeric())
                    .chars()
                    .count()
                    >= 3,
            is_identifier,
            shifted,
        });
    }

    LineMetrics {
        tokens,
        math_symbols,
        operators,
        math_tokens,
        prose_words,
        glyphs,
        digits,
        math_font,
        shifted_symbols,
        sentence_like: max_lower_run >= thresholds.sentence_prose_run,
    }
}

fn display_candidate(metrics: &LineMetrics, thresholds: &FormulaThresholds) -> bool {
    if metrics.sentence_like {
        return false;
    }
    if metrics.math_font {
        return true;
    }
    // A lone operator in prose or a heading ("Bits + Context") is not a
    // display formula; require enough math tokens or symbol density.
    let density_ok = metrics.math_symbols >= 1
        && metrics.glyphs > 0
        && metrics.math_symbols as f32 / metrics.glyphs as f32
            >= thresholds.display_symbol_density
        && metrics.operators >= 1;
    let token_ok = metrics.math_tokens >= 2
        && metrics.operators >= 1
        && metrics.prose_words <= 2;
    density_ok || token_ok
}

fn companion_candidate(metrics: &LineMetrics) -> bool {
    if metrics.sentence_like || metrics.prose_words != 0 {
        return false;
    }
    // A short non-signal line rides along with a stacked display formula.
    let short = (1..=8).contains(&metrics.glyphs);
    // A stacked fraction numerator can hold several numeric terms (e.g. two
    // multi-digit numbers above two fractions). Allow a wider line only when
    // digits dominate; labels like "Stage cmovXX rA, rB" must not ride along.
    let numeric = (1..=16).contains(&metrics.glyphs)
        && metrics.digits >= 4
        && metrics.digits * 2 >= metrics.glyphs;
    short || numeric
}

fn group_metrics(
    tokens: &[usize],
    words: &[Word],
    line_metrics: &[LineMetrics],
    thresholds: &FormulaThresholds,
    body_size: f32,
) -> GroupMetrics {
    let mut glyphs = 0usize;
    let mut math_symbols = 0usize;
    let mut operators = 0usize;
    let mut math_tokens = 0usize;
    let mut prose_words = 0usize;
    let mut math_font = false;
    for &token in tokens {
        let word = &words[token];
        glyphs += glyph_count(word);
        math_symbols += math_symbol_count(word);
        operators += operator_count(word);
        math_font |= word.style.math_font;
    }
    let shifted = line_metrics
        .iter()
        .any(|metrics| metrics.shifted_symbols > 0);
    let baselines: Vec<f32> = tokens
        .iter()
        .map(|&index| word_baseline(&words[index]))
        .collect();
    let median_baseline = median(&baselines);
    let mut lower_run = 0usize;
    let mut max_lower_run = 0usize;
    for &token in tokens {
        let word = &words[token];
        let shifted_word = word_has_script_char(word)
            || (word_font_size(word) <= body_size * 1.6
                && (word_baseline(word) - median_baseline).abs()
                    > thresholds.baseline_shift_factor * word_font_size(word).max(1.0));
        let is_identifier = is_identifier_like(&word.text);
        let has_math = word.style.math_font || math_symbol_count(word) > 0 || shifted_word;
        if has_math && !is_identifier {
            math_tokens += 1;
        }
        if !has_math
            && !is_identifier
            && !contains_digit(&word.text)
            && is_lowercase_prose_word(&word.text)
        {
            prose_words += 1;
        }
        if has_math {
            lower_run = 0;
        } else if is_no_math_lowercase_word(&word.text) {
            lower_run += 1;
            max_lower_run = max_lower_run.max(lower_run);
        } else {
            lower_run = 0;
        }
    }
    GroupMetrics {
        math_symbols,
        operators,
        math_tokens,
        prose_words,
        glyphs,
        math_font,
        shifted,
        sentence_like: max_lower_run >= thresholds.sentence_prose_run,
    }
}

fn group_geometry(
    lines: &[Line],
    start: usize,
    end: usize,
    column_edges: &(f32, f32),
    page_size: (f32, f32),
    body_size: f32,
    body_leading: f32,
    thresholds: &FormulaThresholds,
) -> bool {
    let (left, right) = *column_edges;
    let column_width = (right - left).max(1.0);
    let column_center = (left + right) / 2.0;
    let page_center = page_size.0 / 2.0;

    for line in &lines[start..end] {
        let width = line.rect.width();
        let center = line.rect.x0 + width / 2.0;
        let indented = line.rect.x0 >= left + thresholds.display_indent_factor * body_size;
        let narrow_enough = width <= column_width * thresholds.display_centered_max_width;
        let centered = narrow_enough
            && ((center - column_center).abs() <= 0.12 * column_width
                || (center - page_center).abs()
                    <= thresholds.display_center_tolerance * page_size.0);
        if indented || centered {
            return true;
        }
    }

    let gap_before = start
        .checked_sub(1)
        .map(|previous| lines[start].rect.y0 - lines[previous].rect.y1);
    let gap_after = lines
        .get(end)
        .map(|next| next.rect.y0 - lines[end - 1].rect.y1);
    let threshold = thresholds.separation_gap_factor * body_leading;
    gap_before.is_some_and(|gap| gap >= threshold) || gap_after.is_some_and(|gap| gap >= threshold)
}

fn horizontally_aligned(a: &Rect, b: &Rect, body_size: f32) -> bool {
    let overlap = (a.x1.min(b.x1) - a.x0.max(b.x0)).max(0.0);
    if overlap > 0.0 {
        return true;
    }
    let horizontal_gap = if a.x1 < b.x0 {
        b.x0 - a.x1
    } else if b.x1 < a.x0 {
        a.x0 - b.x1
    } else {
        0.0
    };
    if horizontal_gap <= body_size * 2.0 {
        return true;
    }
    let a_center = a.x0 + a.width() / 2.0;
    let b_center = b.x0 + b.width() / 2.0;
    (a_center - b_center).abs() <= body_size * 2.0
}

fn absorbed_block(line: &Line, words: &[Word]) -> TextBlock {
    let text = line
        .indices
        .iter()
        .map(|&index| words[index].text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    TextBlock {
        id: 0,
        rect: line.rect,
        text,
        kind: BlockKind::Prose,
        translation: None,
    }
}

fn word_font_size(word: &Word) -> f32 {
    if word.style.font_size > 0.0 {
        word.style.font_size
    } else {
        word.rect.height()
    }
}

fn word_baseline(word: &Word) -> f32 {
    if word.style.baseline_y != 0.0 {
        word.style.baseline_y
    } else {
        word.rect.y1
    }
}

fn word_shifted(
    word: &Word,
    median_baseline: f32,
    thresholds: &FormulaThresholds,
    body_size: f32,
) -> bool {
    if word_has_script_char(word) {
        return true;
    }
    // A drop cap or display initial is much larger than body text; its lower
    // baseline is typography, not a math script.
    if word_font_size(word) > body_size * 1.6 {
        return false;
    }
    (word_baseline(word) - median_baseline).abs()
        > thresholds.baseline_shift_factor * word_font_size(word).max(1.0)
}

fn median(values: &[f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f32::total_cmp);
    sorted[sorted.len() / 2]
}

fn glyph_count(word: &Word) -> usize {
    word.text.chars().filter(|ch| !ch.is_whitespace()).count()
}

fn math_symbol_count(word: &Word) -> usize {
    word.text.chars().filter(|ch| is_math_symbol(*ch)).count()
}

fn operator_count(word: &Word) -> usize {
    word.text
        .chars()
        .filter(|ch| is_operator_or_relation(*ch))
        .count()
}

fn is_operator_or_relation(ch: char) -> bool {
    matches!(
        ch,
        '=' | '≠'
            | '<'
            | '≤'
            | '>'
            | '≥'
            | '+'
            | '−'
            | '×'
            | '·'
            | '÷'
            | '∑'
            | '∏'
            | '∫'
            | '√'
            | '∂'
            | '∞'
            | '→'
            | '⇒'
            | '∈'
            | '∉'
            | '⊂'
            | '⊆'
            | '∪'
            | '∩'
    )
}

fn is_math_symbol(ch: char) -> bool {
    is_operator_or_relation(ch)
        || is_script_char(ch)
        || ('\u{0370}'..='\u{03FF}').contains(&ch)
        || ('\u{2190}'..='\u{21FF}').contains(&ch)
        || ('\u{2200}'..='\u{22FF}').contains(&ch)
        || ('\u{2A00}'..='\u{2AFF}').contains(&ch)
}

fn is_script_char(ch: char) -> bool {
    matches!(
        ch,
        '¹' | '²'
            | '³'
            | '⁰'
            | '⁴'
            | '⁵'
            | '⁶'
            | '⁷'
            | '⁸'
            | '⁹'
            | '⁺'
            | '⁻'
            | '⁼'
            | '⁽'
            | '⁾'
            | 'ⁿ'
            | 'ⁱ'
            | '₀'
            | '₁'
            | '₂'
            | '₃'
            | '₄'
            | '₅'
            | '₆'
            | '₇'
            | '₈'
            | '₉'
            | '₊'
            | '₋'
            | '₌'
            | '₍'
            | '₎'
            | 'ₐ'
            | 'ₑ'
            | 'ₒ'
            | 'ₓ'
            | 'ₔ'
            | 'ₕ'
            | 'ₖ'
            | 'ₗ'
            | 'ₘ'
            | 'ₙ'
            | 'ₚ'
            | 'ₛ'
            | 'ₜ'
    )
}

fn word_has_script_char(word: &Word) -> bool {
    word.text.chars().any(is_script_char)
}

fn contains_digit(text: &str) -> bool {
    text.chars().any(|ch| ch.is_ascii_digit())
}

fn is_lowercase_prose_word(text: &str) -> bool {
    let trimmed = text.trim_matches(|ch: char| !ch.is_alphanumeric());
    let letters: Vec<char> = trimmed.chars().filter(|ch| ch.is_alphabetic()).collect();
    !letters.is_empty()
        && trimmed
            .chars()
            .all(|ch| !ch.is_alphabetic() || ch.is_lowercase())
}

fn is_no_math_lowercase_word(text: &str) -> bool {
    let trimmed = text.trim_matches(|ch: char| !ch.is_alphanumeric());
    let letters: Vec<char> = trimmed.chars().filter(|ch| ch.is_alphabetic()).collect();
    letters.len() >= 2
        && trimmed
            .chars()
            .all(|ch| !ch.is_alphabetic() || ch.is_lowercase())
}

fn is_ordinary_lowercase_word(text: &str) -> bool {
    let trimmed = text.trim_matches(|ch: char| !ch.is_alphanumeric());
    let chars: Vec<char> = trimmed.chars().collect();
    chars.len() >= 3 && chars.iter().all(|ch| ch.is_lowercase())
}

fn is_identifier_like(text: &str) -> bool {
    let trimmed = text.trim_matches(|ch: char| ",;()[]{}".contains(ch));
    if trimmed.contains("://")
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('_')
        || trimmed.contains('@')
    {
        return true;
    }
    let chars: Vec<char> = trimmed.chars().collect();
    for index in 0..chars.len() {
        if chars[index] == '.'
            && index > 0
            && index + 1 < chars.len()
            && chars[index - 1].is_alphanumeric()
            && chars[index + 1].is_alphanumeric()
        {
            return true;
        }
    }
    false
}

fn clamp_rect(rect: Rect, page_size: (f32, f32)) -> Rect {
    Rect::new(
        rect.x0.max(0.0),
        rect.y0.max(0.0),
        rect.x1.min(page_size.0),
        rect.y1.min(page_size.1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formula_inside_figure_is_dropped_but_words_stay_absorbed() {
        let segment = FormulaSegment {
            rect: Rect::new(10.0, 10.0, 40.0, 20.0),
            display: false,
            absorbed: vec![TextBlock {
                id: 0,
                rect: Rect::new(10.0, 10.0, 40.0, 20.0),
                text: "x_i".to_owned(),
                kind: BlockKind::Prose,
                translation: None,
            }],
        };
        let outside = FormulaSegment {
            rect: Rect::new(200.0, 200.0, 240.0, 220.0),
            display: true,
            absorbed: vec![TextBlock {
                id: 0,
                rect: Rect::new(200.0, 200.0, 240.0, 220.0),
                text: "a = b".to_owned(),
                kind: BlockKind::Prose,
                translation: None,
            }],
        };
        let figure = Rect::new(0.0, 0.0, 100.0, 100.0);
        let (kept, absorbed) = separate_figure_formulas(vec![segment, outside], &[figure]);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].absorbed[0].text, "a = b");
        assert_eq!(absorbed.len(), 1);
        assert_eq!(absorbed[0].text, "x_i");
    }
}
