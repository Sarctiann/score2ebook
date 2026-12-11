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

#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub rect: Rect,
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
