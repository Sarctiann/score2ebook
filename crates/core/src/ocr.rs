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

    let dpi = format!("{:.0}", raster.dpi);
    let text = run_tesseract(&png, &["-l", lang, "--dpi", &dpi, "tsv"])?;
    Ok(parse_tsv(&text, raster.scale))
}

/// Recognises one drop-cap letter from its raster box. Empty output (a
/// punctuation mark, a staff ornament) returns `None`.
pub fn single_character(raster: &Raster, rect: Rect) -> Result<Option<char>> {
    let (x0, y0, x1, y1) = raster.pixel_bounds(rect);
    if x1 <= x0 || y1 <= y0 {
        return Ok(None);
    }

    let width = x1 - x0;
    let height = y1 - y0;
    let mut data = Vec::with_capacity(width as usize * height as usize);
    for row in 0..height {
        let start = ((y0 + row) * raster.width + x0) as usize;
        data.extend_from_slice(&raster.data[start..start + width as usize]);
    }

    let png = encode_png(&Gray8 {
        width,
        height,
        data,
    })?;
    let dpi = format!("{:.0}", raster.dpi);
    let text = run_tesseract(
        &png,
        &[
            "-l",
            "spa",
            "--dpi",
            &dpi,
            "--psm",
            "10",
            "-c",
            "tessedit_char_whitelist=ABCDEFGHIJKLMNÑOPQRSTUVWXYZ",
        ],
    )?;

    Ok(text
        .chars()
        .find(|ch| ch.is_alphabetic())
        .map(|ch| ch.to_uppercase().next().unwrap_or(ch)))
}

fn run_tesseract(png: &[u8], args: &[&str]) -> Result<String> {
    let mut child = Command::new("tesseract")
        .args(["stdin", "stdout"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| {
            "running tesseract; install it and the Spanish traineddata \
             (see README Prerequisites)"
                .to_owned()
        })?;

    child
        .stdin
        .take()
        .context("tesseract stdin is unavailable")?
        .write_all(png)
        .context("writing the page to tesseract")?;

    let output = child.wait_with_output().context("waiting for tesseract")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        anyhow::bail!("tesseract failed: {}", stderr.trim());
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
