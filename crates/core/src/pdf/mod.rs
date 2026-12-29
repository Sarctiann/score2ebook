//! MuPDF access. The only place in the workspace that knows about the engine:
//! `native` wraps the `mupdf` crate, `wasm` calls MuPDF.js. Both keep the same
//! rules (top-left points, origin subtraction, region window).
//!
//! mupdf reports page bounds and text boxes in top-left space already, so no
//! coordinate flip happens here or anywhere else. If a future engine version
//! changes that, this module is the only place to fix.

use crate::model::Rect;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImageRect {
    pub rect: Rect,
    pub width_px: u32,
    pub height_px: u32,
}

/// One vector path painted on the page: its box and how it was drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawingGroup {
    pub rect: Rect,
    pub items: usize,
    pub filled: bool,
    pub stroked: bool,
}

/// Transient style extracted with a word. Never serialized: the book
/// classifier consumes it at detection time and the model keeps only kinds.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WordStyle {
    pub font_size: f32,
    pub bold: bool,
    pub italic: bool,
    pub monospace: bool,
    pub math_font: bool,
    pub baseline_y: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub rect: Rect,
    pub style: WordStyle,
}

/// Font-name classification lives here so no backend leaks engine font types
/// into the rest of the crate.
pub(crate) fn is_monospace_font(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "courier",
        "mono",
        "consolas",
        "menlo",
        "inconsolata",
        "typewriter",
        "cmtt",
        "fixed",
        "source code",
        "lucida console",
        "lucidaconsole",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

pub(crate) fn is_math_font(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "math", "stix", "cmsy", "cmmi", "cmex", "msam", "msbm", "lmmi", "lmsy", "lmex", "euclid",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

pub(crate) fn is_bold_font_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["bold", "black", "heavy", "semibold", "demi"]
        .iter()
        .any(|needle| lower.contains(needle))
}

pub(crate) fn is_italic_font_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["italic", "oblique", "slant"]
        .iter()
        .any(|needle| lower.contains(needle))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gray8 {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// Three bytes per pixel, row-major, no padding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rgb8 {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(not(target_arch = "wasm32"))]
pub use native::{Page, PdfDoc};

#[cfg(target_arch = "wasm32")]
mod wasm;
#[cfg(target_arch = "wasm32")]
pub use wasm::{Page, PdfDoc};
