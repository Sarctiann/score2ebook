//! Prints one page's primitives as JSON, so the web client's engine shim can be
//! compared with the native backend on exactly the same input.
//!
//! Usage: `cargo run -p score2ebook-core --example dump_page -- <pdf> <page>`

use std::path::Path;

use score2ebook_core::pdf::PdfDoc;

fn round(value: f32) -> f64 {
    (value as f64 * 100.0).round() / 100.0
}

/// FNV-1a, 64 bit. Implemented here and in the web harness so both sides hash
/// the rendered pixels the same way.
fn fnv1a(data: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in data {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("usage: dump_page <pdf> <page>");
    let index: usize = args
        .next()
        .expect("usage: dump_page <pdf> <page>")
        .parse()
        .expect("page index");

    let pdf = PdfDoc::open(Path::new(&path)).expect("open pdf");
    let page = pdf.page(index).expect("load page");
    let (width, height) = page.size();
    let (ox, oy) = page.origin();

    let words: Vec<serde_json::Value> = page
        .words()
        .unwrap_or_default()
        .into_iter()
        .map(|word| {
            serde_json::json!({
                "text": word.text,
                "rect": [round(word.rect.x0), round(word.rect.y0),
                         round(word.rect.x1), round(word.rect.y1)],
            })
        })
        .collect();

    let drawings: Vec<serde_json::Value> = page
        .drawing_groups()
        .unwrap_or_default()
        .into_iter()
        .map(|drawing| {
            serde_json::json!({
                "rect": [round(drawing.rect.x0), round(drawing.rect.y0),
                         round(drawing.rect.x1), round(drawing.rect.y1)],
                "items": drawing.items,
                "filled": drawing.filled,
                "stroked": drawing.stroked,
            })
        })
        .collect();

    let images: Vec<serde_json::Value> = page
        .image_rects()
        .unwrap_or_default()
        .into_iter()
        .map(|image| {
            serde_json::json!({
                "rect": [round(image.rect.x0), round(image.rect.y0),
                         round(image.rect.x1), round(image.rect.y1)],
                "width_px": image.width_px,
                "height_px": image.height_px,
            })
        })
        .collect();

    let pixmap_hash = page
        .pixmap([2.0, 0.0, 0.0, 2.0, 0.0, 0.0])
        .map(|pixmap| {
            serde_json::json!({
                "width": pixmap.width,
                "height": pixmap.height,
                "hash": format!("{:016x}", fnv1a(&pixmap.data)),
            })
        })
        .unwrap_or(serde_json::Value::Null);

    let described = serde_json::json!({
        "size": [round(width), round(height)],
        "origin": [round(ox), round(oy)],
        "rotation": page.rotation(),
        "words": words,
        "drawings": drawings,
        "images": images,
        "pixmap": pixmap_hash,
        "image_dpi": page.image_dpi().ok().flatten().map(round),
        "image_cover": round(page.image_cover().unwrap_or(0.0)),
    });

    println!("{}", serde_json::to_string(&described).unwrap());
}
