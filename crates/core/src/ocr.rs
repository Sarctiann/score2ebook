//! Tesseract OCR: the CLI speaks TSV, this module turns it into our words.

use std::io::Write;
use std::process::{Command, Stdio};

use anyhow::{Context, Result};

use crate::model::Rect;
use crate::pdf::{Gray8, Word};
use crate::raster::Raster;
use crate::render::encode_png;

/// Words below this confidence are noise from staves and ornaments.
const MIN_CONFIDENCE: f32 = 40.0;
/// Boxes shorter than this (in pixels) are punctuation noise.
const MIN_HEIGHT_PX: f32 = 8.0;

/// Parses Tesseract's TSV. `scale` is pixels per PDF point.
pub fn parse_tsv(text: &str, scale: f32) -> Vec<Word> {
    let mut words = Vec::new();
    let scale = scale.max(0.01);

    for line in text.lines().skip(1) {
        let columns: Vec<&str> = line.split('\t').collect();
        if columns.len() < 12 || columns[0] != "5" {
            continue;
        }

        let confidence: f32 = columns[10].parse().unwrap_or(0.0);
        if confidence < MIN_CONFIDENCE {
            continue;
        }
        let label = columns[11].trim();
        if label.is_empty() {
            continue;
        }
        let label = normalize_roman_label(label);

        let height: f32 = columns[9].parse().unwrap_or(0.0);
        if height < MIN_HEIGHT_PX {
            continue;
        }

        let left: f32 = columns[6].parse().unwrap_or(0.0);
        let top: f32 = columns[7].parse().unwrap_or(0.0);
        let width: f32 = columns[8].parse().unwrap_or(0.0);

        words.push(Word {
            text: label,
            rect: Rect::new(
                left / scale,
                top / scale,
                (left + width) / scale,
                (top + height) / scale,
            ),
        });
    }

    words
}

/// Tesseract reads `II-V-I` as `Il-V-1` or `II-V-1` at low confidence; a
/// hyphenated run of Roman-looking characters is a chord sequence.
fn normalize_roman_label(label: &str) -> String {
    let core_end = label.trim_end_matches(['.', ',', ';', ':']).len();
    let (core, tail) = label.split_at(core_end);
    if !core.contains('-') {
        return label.to_owned();
    }

    let groups: Vec<&str> = core.split('-').collect();
    if groups.len() < 2
        || groups
            .iter()
            .any(|group| group.is_empty() || !group.chars().all(|ch| "IlVvXx1".contains(ch)))
    {
        return label.to_owned();
    }

    let mut out = String::new();
    for (index, group) in groups.iter().enumerate() {
        if index > 0 {
            out.push('-');
        }
        out.extend(group.chars().map(|ch| match ch {
            'l' | '1' => 'I',
            'v' => 'V',
            'x' => 'X',
            other => other,
        }));
    }
    out.push_str(tail);
    out
}

/// Runs Tesseract over the raster and returns its words in raster points.
pub fn words(raster: &Raster, lang: &str) -> Result<Vec<Word>> {
    let png = encode_png(&Gray8 {
        width: raster.width,
        height: raster.height,
        data: raster.data.clone(),
    })?;

    let mut child = Command::new("tesseract")
        .args([
            "stdin",
            "stdout",
            "-l",
            lang,
            "--dpi",
            &format!("{:.0}", raster.dpi),
            "tsv",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| {
            format!(
                "running tesseract; install it and the {lang} traineddata \
                 (see README Prerequisites)"
            )
        })?;

    child
        .stdin
        .take()
        .context("tesseract stdin is unavailable")?
        .write_all(&png)
        .context("writing the page to tesseract")?;

    let output = child.wait_with_output().context("waiting for tesseract")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("tesseract failed: {}", stderr.trim());
    }

    let text = String::from_utf8_lossy(&output.stdout);
    Ok(parse_tsv(&text, raster.scale))
}
