#![cfg(target_arch = "wasm32")]

//! The browser client: a session over `core`, driven from a Web Worker, with
//! the same request paths the desktop server exposes.

use wasm_bindgen::prelude::*;

/// Full detection for a PDF, in the same shape the golden file uses. Used by
/// the parity harness to compare wasm detection with the frozen native output.
#[wasm_bindgen]
pub fn debug_detect(bytes: &[u8]) -> Result<String, JsValue> {
    let pdf = score2ebook_core::pdf::PdfDoc::open_bytes(bytes, "debug.pdf")
        .map_err(|error| JsValue::from_str(&format!("{error:#}")))?;
    let document = score2ebook_core::pipeline::detect(&pdf, &score2ebook_core::pipeline::Options::default())
        .map_err(|error| JsValue::from_str(&format!("{error:#}")))?;
    let round = |value: f32| (value as f64 * 100.0).round() / 100.0;
    let value = serde_json::json!({
        "pages": document.pages.iter().map(|page| serde_json::json!({
            "index": page.index,
            "kind": format!("{:?}", page.kind),
            "regions": page.regions.iter().map(|region| serde_json::json!({
                "rect": [round(region.rect.x0), round(region.rect.y0),
                         round(region.rect.x1), round(region.rect.y1)],
                "caption": region.caption,
                "system_ids": region.system_ids,
                "angle_deg": region.angle_deg.map(round),
            })).collect::<Vec<_>>(),
            "systems": page.systems.iter().map(|system| serde_json::json!({
                "angle_deg": round(system.angle_deg),
                "staves": system.staves.len(),
            })).collect::<Vec<_>>(),
            "absorbed_blocks": page.absorbed_blocks,
            "findings": page.findings.len(),
        })).collect::<Vec<_>>(),
        "chapters": document.chapters.iter().map(|chapter| serde_json::json!({
            "page": chapter.page,
            "title": chapter.title,
        })).collect::<Vec<_>>(),
    });
    Ok(value.to_string())
}

/// One page's primitives as JSON. Used by the parity harness to prove the wasm
/// engine shim sees the same page as the native backend.
#[wasm_bindgen]
pub fn debug_page_primitives(bytes: &[u8], page: u32) -> Result<String, JsValue> {
    let pdf = score2ebook_core::pdf::PdfDoc::open_bytes(bytes, "debug.pdf")
        .map_err(|error| JsValue::from_str(&format!("{error:#}")))?;
    let page = pdf
        .page(page as usize)
        .map_err(|error| JsValue::from_str(&format!("{error:#}")))?;
    let (width, height) = page.size();
    let (ox, oy) = page.origin();
    let round = |value: f32| (value as f64 * 100.0).round() / 100.0;

    let value = serde_json::json!({
        "size": [round(width), round(height)],
        "origin": [round(ox), round(oy)],
        "rotation": page.rotation(),
        "words": page.words().unwrap_or_default().into_iter().map(|word| {
            serde_json::json!({
                "text": word.text,
                "rect": [round(word.rect.x0), round(word.rect.y0),
                         round(word.rect.x1), round(word.rect.y1)],
            })
        }).collect::<Vec<_>>(),
        "drawings": page.drawing_groups().unwrap_or_default().into_iter().map(|group| {
            serde_json::json!({
                "rect": [round(group.rect.x0), round(group.rect.y0),
                         round(group.rect.x1), round(group.rect.y1)],
                "items": group.items,
                "filled": group.filled,
                "stroked": group.stroked,
            })
        }).collect::<Vec<_>>(),
        "images": page.image_rects().unwrap_or_default().into_iter().map(|image| {
            serde_json::json!({
                "rect": [round(image.rect.x0), round(image.rect.y0),
                         round(image.rect.x1), round(image.rect.y1)],
                "width_px": image.width_px,
                "height_px": image.height_px,
            })
        }).collect::<Vec<_>>(),
        "image_cover": round(page.image_cover().unwrap_or(0.0)),
        "image_dpi": page.image_dpi().ok().flatten().map(round),
    });
    Ok(value.to_string())
}
