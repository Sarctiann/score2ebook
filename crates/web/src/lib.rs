//! The browser client: a session over `core`, driven from a Web Worker, with
//! the same request paths the desktop server exposes.

#![cfg(target_arch = "wasm32")]

pub mod session;
pub mod store;

use js_sys::{Object, Reflect, Uint8Array};
use wasm_bindgen::prelude::*;

use score2ebook_ui::response::Response;

use crate::session::Session;
use crate::store::DraftStore;

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
}

#[wasm_bindgen]
pub struct WebClient {
    editor: Option<score2ebook_ui::editor::Editor>,
    pending: Option<Session>,
    /// Edits serialised since the last drain; the worker writes them out.
    drafts: DraftStore,
}

#[wasm_bindgen]
impl WebClient {
    #[wasm_bindgen(constructor)]
    pub fn new() -> WebClient {
        WebClient {
            editor: None,
            pending: None,
            drafts: DraftStore::default(),
        }
    }

    /// Opens a PDF or a `.S2E` bundle from memory. Returns
    /// `{"pages": n, "needingOcr": [..]}`; the pages listed there must be
    /// recognised before `detect`. A bundle restores its saved project, so it
    /// returns `"restored": true` and needs neither OCR nor detection.
    pub fn open(
        &mut self,
        name: &str,
        bytes: &[u8],
        pages: Option<String>,
    ) -> Result<String, JsValue> {
        if score2ebook_core::bundle::is_bundle(bytes) {
            return self.open_bundle(name, bytes);
        }
        let session = Session::open(name, bytes, pages)
            .map_err(|error| JsValue::from_str(&format!("{error:#}")))?;
        let scanned = session
            .scanned_pages()
            .map_err(|error| JsValue::from_str(&format!("{error:#}")))?;
        let total = {
            let pdf = score2ebook_core::pdf::PdfDoc::open_bytes(bytes, name)
                .map_err(|error| JsValue::from_str(&format!("{error:#}")))?;
            pdf.page_count()
                .map_err(|error| JsValue::from_str(&format!("{error:#}")))?
        };
        self.editor = None;
        self.pending = Some(session);
        Ok(serde_json::json!({ "pages": total, "needingOcr": scanned }).to_string())
    }

    /// The raster to recognise for a scanned page: `[width, height, scale, data]`.
    pub fn ocr_raster(&mut self, page: u32) -> Result<JsValue, JsValue> {
        let session = self
            .pending
            .as_ref()
            .ok_or_else(|| JsValue::from_str("no document is open"))?;
        let (width, height, scale, data) = session
            .ocr_raster(page)
            .map_err(|error| JsValue::from_str(&format!("{error:#}")))?;
        let array = js_sys::Array::new();
        array.push(&JsValue::from_f64(width as f64));
        array.push(&JsValue::from_f64(height as f64));
        array.push(&JsValue::from_f64(scale as f64));
        let bytes = Uint8Array::new_with_length(data.len() as u32);
        bytes.copy_from(&data);
        array.push(&bytes);
        Ok(array.into())
    }

    /// Stores the words recognised for a page, in raster pixels.
    pub fn put_words(&mut self, page: u32, scale: f32, tsv: &str) -> Result<(), JsValue> {
        let session = self
            .pending
            .as_ref()
            .ok_or_else(|| JsValue::from_str("no document is open"))?;
        session
            .put_words(page, scale, tsv)
            .map_err(|error| JsValue::from_str(&format!("{error:#}")))
    }

    /// Runs detection and opens the editor.
    pub fn detect(&mut self) -> Result<String, JsValue> {
        let session = self
            .pending
            .take()
            .ok_or_else(|| JsValue::from_str("no document is open"))?;
        let editor = session
            .detect(Box::new(self.drafts.clone()))
            .map_err(|error| JsValue::from_str(&format!("{error:#}")))?;
        self.editor = Some(editor);
        let meta = self
            .editor
            .as_mut()
            .ok_or_else(|| JsValue::from_str("no document is open"))?
            .respond("GET", "/api/meta", &[]);
        Ok(String::from_utf8_lossy(&meta.body).into_owned())
    }

    /// The project as JSON, so JavaScript can keep it for the editor page.
    pub fn project_json(&mut self) -> Result<String, JsValue> {
        let editor = self
            .editor
            .as_mut()
            .ok_or_else(|| JsValue::from_str("no document is open"))?;
        let project = editor
            .project()
            .map_err(|error| JsValue::from_str(&format!("{error:#}")))?;
        serde_json::to_string(&project).map_err(|error| JsValue::from_str(&error.to_string()))
    }

    /// Opens a project saved by `project_json` without running detection again.
    pub fn restore(&mut self, name: &str, bytes: &[u8], project: &str) -> Result<(), JsValue> {
        // The stored session keeps whatever the start page had: a PDF, or the
        // `.S2E` bundle it came from. Either way the editor needs the PDF.
        let pdf = score2ebook_core::bundle::pdf_bytes(bytes)
            .map_err(|error| JsValue::from_str(&format!("{error:#}")))?;
        let editor = Session::restore(name, &pdf, project, Box::new(self.drafts.clone()))
            .map_err(|error| JsValue::from_str(&format!("{error:#}")))?;
        self.editor = Some(editor);
        self.pending = None;
        Ok(())
    }

    /// The newest project the editor saved, if anything changed since the last
    /// call. The worker persists it to IndexedDB.
    pub fn take_draft(&mut self) -> Option<String> {
        self.drafts.take()
    }

    /// The HTTP-shaped router the page talks to through the fetch bridge.
    pub fn handle(&mut self, method: &str, path: &str, body: &[u8]) -> Result<JsValue, JsValue> {
        let response = self.route(method, path, body);
        into_js(response)
    }
}

impl WebClient {
    /// Restores a `.S2E` bundle: the source PDF inside it plus the project it
    /// carries. Detection already ran when the bundle was written.
    fn open_bundle(&mut self, name: &str, bytes: &[u8]) -> Result<String, JsValue> {
        let (pdf, project) =
            score2ebook_core::bundle::read_bundle_bytes(bytes).map_err(|error| {
                JsValue::from_str(&format!(
                    "this is not a PDF and not a score2ebook bundle: {error:#}"
                ))
            })?;
        let project_json = serde_json::to_string(&project)
            .map_err(|error| JsValue::from_str(&error.to_string()))?;
        let editor = Session::restore(name, &pdf, &project_json, Box::new(self.drafts.clone()))
            .map_err(|error| JsValue::from_str(&format!("{error:#}")))?;
        let total = {
            let pdf = score2ebook_core::pdf::PdfDoc::open_bytes(&pdf, name)
                .map_err(|error| JsValue::from_str(&format!("{error:#}")))?;
            pdf.page_count()
                .map_err(|error| JsValue::from_str(&format!("{error:#}")))?
        };
        self.editor = Some(editor);
        self.pending = None;
        Ok(serde_json::json!({
            "pages": total,
            "needingOcr": [],
            "restored": true,
        })
        .to_string())
    }

    fn route(&mut self, method: &str, path: &str, body: &[u8]) -> Response {
        let clean = path.split(['?', '#']).next().unwrap_or(path);
        match (method, clean) {
            ("GET", "/api/recent") => Response::json(serde_json::json!({ "recent": [] })),
            ("POST", "/api/recent/remove") => Response::json(serde_json::json!({})),
            ("POST", "/api/open-path") => {
                Response::text(400, "opening a path is not available in the browser")
            }
            _ => match &mut self.editor {
                Some(editor) => editor.respond(method, path, body),
                None => Response::text(409, "no document is open"),
            },
        }
    }
}

fn into_js(response: Response) -> Result<JsValue, JsValue> {
    let object = Object::new();
    Reflect::set(
        &object,
        &"status".into(),
        &JsValue::from_f64(response.status as f64),
    )?;
    Reflect::set(
        &object,
        &"contentType".into(),
        &JsValue::from_str(response.content_type),
    )?;
    let filename = match &response.filename {
        Some(filename) => JsValue::from_str(filename),
        None => JsValue::NULL,
    };
    Reflect::set(&object, &"filename".into(), &filename)?;
    let bytes = Uint8Array::new_with_length(response.body.len() as u32);
    bytes.copy_from(&response.body);
    Reflect::set(&object, &"body".into(), &bytes)?;
    Ok(object.into())
}

/// Full detection for a PDF, in the same shape the golden file uses. Used by
/// the parity harness to compare wasm detection with the frozen native output.
#[wasm_bindgen]
pub fn debug_detect(bytes: &[u8]) -> Result<String, JsValue> {
    let pdf = score2ebook_core::pdf::PdfDoc::open_bytes(bytes, "debug.pdf")
        .map_err(|error| JsValue::from_str(&format!("{error:#}")))?;
    let document = score2ebook_core::pipeline::detect(
        &pdf,
        &score2ebook_core::pipeline::Options::default(),
    )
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

/// One page's primitives as JSON, for the engine parity harness.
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
