//! Tesseract OCR: the CLI speaks TSV, this module turns it into our words.

#[cfg(not(target_arch = "wasm32"))]
use std::ffi::OsStr;
#[cfg(not(target_arch = "wasm32"))]
use std::io::Write;
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::process::{Command, Stdio};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::OnceLock;

#[cfg(not(target_arch = "wasm32"))]
use anyhow::Result;
#[cfg(not(target_arch = "wasm32"))]
use anyhow::Context;

use crate::model::Rect;
use crate::pdf::Word;
#[cfg(not(target_arch = "wasm32"))]
use crate::pdf::Gray8;
#[cfg(not(target_arch = "wasm32"))]
use crate::raster::Raster;
#[cfg(not(target_arch = "wasm32"))]
use crate::render::encode_png;

/// Words below this confidence are noise from staves and ornaments.
const MIN_CONFIDENCE: f32 = 40.0;
/// Boxes shorter than this (in pixels) are punctuation noise.
const MIN_HEIGHT_PX: f32 = 8.0;

/// The Tesseract binary and, when we ship it, its model directory.
#[derive(Debug, Clone, PartialEq)]
#[cfg(not(target_arch = "wasm32"))]
pub struct OcrTool {
    pub binary: PathBuf,
    pub tessdata: Option<PathBuf>,
}

#[cfg(not(target_arch = "wasm32"))]
static CONFIGURED: OnceLock<PathBuf> = OnceLock::new();

/// Sets the sidecar directory once per process; later calls are ignored.
#[cfg(not(target_arch = "wasm32"))]
pub fn configure(tool_dir: PathBuf) {
    let _ = CONFIGURED.set(tool_dir);
}

/// CLI hook: tries `tesseract/` next to the executable, then the macOS
/// `Contents/Resources/tesseract/` layout. Absence is fine: `resolve` falls
/// back to `PATH`.
#[cfg(not(target_arch = "wasm32"))]
pub fn configure_next_to_exe() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(dir) = exe.parent() else {
        return;
    };
    if let Some(found) = next_to_exe_candidates(dir)
        .into_iter()
        .find(|candidate| candidate.join("bin").join(exe_name()).is_file())
    {
        configure(found);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn next_to_exe_candidates(exe_dir: &Path) -> Vec<PathBuf> {
    vec![
        exe_dir.join("tesseract"),
        exe_dir.join("..").join("Resources").join("tesseract"),
    ]
}

#[cfg(not(target_arch = "wasm32"))]
fn exe_name() -> &'static str {
    if cfg!(windows) {
        "tesseract.exe"
    } else {
        "tesseract"
    }
}

/// Resolves once, caching nothing: `tool()` recomputes from the current
/// process state so tests and the app share one code path.
#[cfg(not(target_arch = "wasm32"))]
pub fn tool() -> Result<OcrTool> {
    resolve(
        CONFIGURED.get().map(PathBuf::as_path),
        std::env::var_os("S2E_TESSERACT")
            .map(PathBuf::from)
            .as_deref(),
        std::env::var_os("S2E_TESSDATA")
            .map(PathBuf::from)
            .as_deref(),
        std::env::var_os("PATH").as_deref(),
    )
}

#[cfg(not(target_arch = "wasm32"))]
pub fn resolve(
    configured: Option<&Path>,
    env_binary: Option<&Path>,
    env_tessdata: Option<&Path>,
    path_var: Option<&OsStr>,
) -> Result<OcrTool> {
    if let Some(binary) = env_binary {
        return Ok(OcrTool {
            binary: binary.to_path_buf(),
            tessdata: env_tessdata.map(Path::to_path_buf),
        });
    }

    if let Some(dir) = configured {
        let binary = dir.join("bin").join(exe_name());
        if binary.is_file() {
            return Ok(OcrTool {
                binary,
                tessdata: Some(dir.join("tessdata")),
            });
        }
    }

    if let Some(found) = path_var.and_then(find_on_path) {
        return Ok(OcrTool {
            binary: found,
            tessdata: env_tessdata.map(Path::to_path_buf),
        });
    }

    anyhow::bail!(
        "tesseract was not found. Set S2E_TESSERACT to its path, run \
         `cargo xtask fetch-ocr` for a bundled copy, or install tesseract \
         with the Spanish traineddata (see README Prerequisites)"
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn find_on_path(path_var: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(path_var)
        .map(|dir| dir.join(exe_name()))
        .find(|candidate| candidate.is_file())
}

/// Parses Tesseract's TSV. `scale` is pixels per PDF point.
pub fn parse_tsv(text: &str, scale: f32) -> Vec<Word> {
    parse_tsv_with(text, scale, MIN_CONFIDENCE)
}

/// Parses Tesseract's TSV, keeping words at or above `min_confidence`.
///
/// A targeted pass lowers the floor: the user asked for this area, so a word
/// the page-level pass would call noise is worth showing and editing.
pub fn parse_tsv_with(text: &str, scale: f32, min_confidence: f32) -> Vec<Word> {
    let mut words = Vec::new();
    let scale = scale.max(0.01);

    for line in text.lines().skip(1) {
        let columns: Vec<&str> = line.split('\t').collect();
        if columns.len() < 12 || columns[0] != "5" {
            continue;
        }

        let confidence: f32 = columns[10].parse().unwrap_or(0.0);
        if confidence < min_confidence {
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

        let rect = Rect::new(
            left / scale,
            top / scale,
            (left + width) / scale,
            (top + height) / scale,
        );
        words.push(Word {
            text: label,
            rect,
            style: crate::pdf::WordStyle {
                font_size: rect.height(),
                baseline_y: rect.y1,
                ..crate::pdf::WordStyle::default()
            },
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

/// Parses Tesseract's TSV into words in raster points. Exposed so the browser,
/// which runs Tesseract.js, shares one parser with the desktop app.
pub fn words_from_tsv(tsv: &str, scale: f32) -> Vec<Word> {
    parse_tsv_with(tsv, scale, MIN_CONFIDENCE)
}

/// Runs Tesseract over the raster and returns its words in raster points.
#[cfg(not(target_arch = "wasm32"))]
pub fn words(raster: &Raster, lang: &str) -> Result<Vec<Word>> {
    words_with(raster, lang, None, MIN_CONFIDENCE)
}

/// Runs Tesseract with an explicit page segmentation mode and confidence
/// floor. `psm` keeps Tesseract's automatic segmentation when `None`.
#[cfg(not(target_arch = "wasm32"))]
pub fn words_with(
    raster: &Raster,
    lang: &str,
    psm: Option<u8>,
    min_confidence: f32,
) -> Result<Vec<Word>> {
    let png = encode_png(&Gray8 {
        width: raster.width,
        height: raster.height,
        data: raster.data.clone(),
    })?;

    let dpi = format!("{:.0}", raster.dpi);
    let psm = psm.map(|value| value.to_string());
    let mut args: Vec<&str> = vec!["-l", lang, "--dpi", dpi.as_str()];
    if let Some(psm) = &psm {
        args.push("--psm");
        args.push(psm);
    }
    args.push("tsv");
    let text = run_tesseract(&png, &args)?;
    Ok(parse_tsv_with(&text, raster.scale, min_confidence))
}

/// Recognises one drop-cap letter from its raster box. Empty output (a
/// punctuation mark, a staff ornament) returns `None`.
#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
fn run_tesseract(png: &[u8], args: &[&str]) -> Result<String> {
    let tool = tool()?;
    let mut command = Command::new(&tool.binary);
    command.args(["stdin", "stdout"]);
    if let Some(tessdata) = &tool.tessdata {
        command.arg("--tessdata-dir").arg(tessdata);
    }
    let mut child = command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("running {}", tool.binary.display()))?;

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

/// Which page the detector is working on. Native Tesseract reads the raster it
/// is given; the browser reads the words recognised for this page.
#[cfg(not(target_arch = "wasm32"))]
pub fn set_current_page(_page: u32) {}

/// Stores the words the browser recognised for a page, already in raster
/// points. The detector then finds them synchronously during detection.
#[cfg(target_arch = "wasm32")]
pub fn put_words(page: u32, words: Vec<Word>) {
    wasm::CACHE.with(|cache| {
        cache.borrow_mut().insert(page, words);
    });
}

#[cfg(target_arch = "wasm32")]
pub fn set_current_page(page: u32) {
    wasm::CURRENT.with(|current| current.set(page));
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    use anyhow::{anyhow, bail, Result};

    use crate::model::Rect;
    use crate::pdf::Word;
    use crate::raster::Raster;

    thread_local! {
        pub(super) static CACHE: RefCell<HashMap<u32, Vec<Word>>> = RefCell::new(HashMap::new());
        pub(super) static CURRENT: Cell<u32> = const { Cell::new(0) };
    }

    fn current() -> u32 {
        CURRENT.with(|current| current.get())
    }

    pub fn words(_raster: &Raster, _lang: &str) -> Result<Vec<Word>> {
        let page = current();
        CACHE
            .with(|cache| cache.borrow().get(&page).cloned())
            .ok_or_else(|| {
                anyhow!("OCR has not run for page {page}; the browser recognises scanned pages first")
            })
    }

    /// A box-level recognition needs a second pass the browser cannot run
    /// synchronously yet.
    pub fn words_with(
        _raster: &Raster,
        _lang: &str,
        _psm: Option<u8>,
        _min_confidence: f32,
    ) -> Result<Vec<Word>> {
        bail!("recognising a box is not available in the browser yet")
    }

    pub fn single_character(_raster: &Raster, _rect: Rect) -> Result<Option<char>> {
        Ok(None)
    }
}

#[cfg(target_arch = "wasm32")]
pub use wasm::{single_character, words, words_with};
