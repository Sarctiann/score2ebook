//! Local, read-only preview of a converted book.

#[cfg(not(target_arch = "wasm32"))]
pub mod ws;
pub mod changes;
pub mod display;
pub mod editor;
pub mod progress;
pub mod response;
pub mod version;

#[cfg(not(target_arch = "wasm32"))]
pub mod http;
#[cfg(not(target_arch = "wasm32"))]
pub mod launcher;
#[cfg(not(target_arch = "wasm32"))]
pub mod session;

use std::collections::HashMap;
#[cfg(not(target_arch = "wasm32"))]
use std::io::Write;
#[cfg(not(target_arch = "wasm32"))]
use std::net::{SocketAddr, TcpListener};

#[cfg(not(target_arch = "wasm32"))]
use anyhow::Result;
use score2ebook_core::epub::{chapter_xhtml, EpubBook};
use score2ebook_core::model::{Document, PageKind};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::project::UiSettings;
use score2ebook_core::render::Image;
use serde_json::json;

use crate::response::Response;

/// Where one PDF page lands in the generated EPUB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageLocation {
    pub page: u32,
    pub kind: PageKind,
    /// 1-based chapter file, matching `OEBPS/text/chN.xhtml`.
    pub chapter: usize,
    /// Anchor id inside that chapter; empty when no page has content yet.
    pub anchor: String,
    pub has_content: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub width: u32,
    pub height: u32,
    pub width_mm: f64,
    pub height_mm: f64,
}

/// CSS-pixel viewports for the target readers, portrait, with the physical
/// size of the panel they stand for.
pub const PRESETS: &[Preset] = &[
    Preset {
        id: "6",
        label: "6\"",
        width: 536,
        height: 724,
        // 1072x1448 at 300 ppi.
        width_mm: 90.8,
        height_mm: 122.6,
    },
    Preset {
        id: "7",
        label: "7\"",
        width: 632,
        height: 840,
        // 1264x1680 at 300 ppi.
        width_mm: 107.0,
        height_mm: 142.2,
    },
    Preset {
        id: "10",
        label: "10\"",
        width: 702,
        height: 936,
        // 6x8 in.
        width_mm: 152.4,
        height_mm: 203.2,
    },
];

pub fn page_locations(doc: &Document, book: &EpubBook) -> Vec<PageLocation> {
    let mut page_chapter: HashMap<u32, usize> = HashMap::new();
    for (index, chapter) in book.chapters.iter().enumerate() {
        for item in &chapter.items {
            page_chapter.entry(item.page()).or_insert(index + 1);
        }
    }

    let mut last_chapter = 0usize;
    let mut last_anchor = String::new();

    doc.pages
        .iter()
        .map(|page| {
            let (chapter, anchor, has_content) =
                if let Some(&chapter) = page_chapter.get(&page.index) {
                    last_chapter = chapter;
                    last_anchor = format!("p{}", page.index);
                    (chapter, last_anchor.clone(), true)
                } else {
                    (last_chapter, last_anchor.clone(), false)
                };

            PageLocation {
                page: page.index,
                kind: page.kind,
                chapter,
                anchor,
                has_content,
            }
        })
        .collect()
}

pub fn meta_json(doc: &Document, book: &EpubBook) -> serde_json::Value {
    meta_json_with_ui(doc, book, &UiSettings::default())
}

pub fn meta_json_with_ui(doc: &Document, book: &EpubBook, ui: &UiSettings) -> serde_json::Value {
    meta_json_with_ui_page(doc, book, ui, None)
}

pub fn meta_json_with_ui_page(
    doc: &Document,
    book: &EpubBook,
    ui: &UiSettings,
    page: Option<u32>,
) -> serde_json::Value {
    let pages: Vec<_> = page_locations(doc, book)
        .into_iter()
        .map(|location| {
            json!({
                "page": location.page,
                "kind": match location.kind {
                    PageKind::Vector => "vector",
                    PageKind::Scanned => "scanned",
                },
                "chapter": location.chapter,
                "anchor": location.anchor,
                "has_content": location.has_content,
            })
        })
        .collect();

    let mut ui = serde_json::to_value(ui).unwrap_or_else(|_| json!({}));
    if let Some(page) = page {
        ui["current_page"] = json!(page);
    }

    json!({
        "version": env!("S2E_VERSION"),
        "pages": pages,
        "presets": presets_json(),
        "ui": ui,
        "read_only": true,
        "editor": false,
    })
}

pub fn presets_json() -> serde_json::Value {
    serde_json::Value::Array(
        PRESETS
            .iter()
            .map(|preset| {
                json!({
                    "id": preset.id,
                    "label": preset.label,
                    "width": preset.width,
                    "height": preset.height,
                    "width_mm": preset.width_mm,
                    "height_mm": preset.height_mm,
                })
            })
            .collect(),
    )
}

/// A read-only two-pane preview backed by one open PDF.
pub struct Preview {
    pdf: PdfDoc,
    doc: Document,
    book: EpubBook,
    dpi: f32,
    ui: UiSettings,
    page: Option<u32>,
    pages: HashMap<u32, Vec<u8>>,
}

impl Preview {
    pub fn new(pdf: PdfDoc, doc: Document, book: EpubBook, dpi: f32) -> Self {
        Self {
            pdf,
            doc,
            book,
            dpi,
            ui: UiSettings::default(),
            page: None,
            pages: HashMap::new(),
        }
    }

    pub fn with_ui(mut self, ui: UiSettings) -> Self {
        self.ui = ui;
        self
    }

    pub fn with_page(mut self, page: Option<u32>) -> Self {
        self.page = page;
        self
    }

    pub fn respond(&mut self, request_path: &str) -> Response {
        self.handle("GET", request_path, &[])
    }

    pub fn handle(&mut self, method: &str, request_path: &str, _body: &[u8]) -> Response {
        if method != "GET" {
            return Response::text(405, "method not allowed");
        }
        if request_path == "/api/display" {
            return Response::json(crate::display::list());
        }
        if let Some(query) = request_path.strip_prefix("/api/display?") {
            return Response::json(crate::display::lookup(query));
        }
        let path = request_path
            .split(['?', '#'])
            .next()
            .unwrap_or(request_path);

        match path {
            "/" => Response::ok(
                "text/html; charset=utf-8",
                include_str!("../assets/app.html").as_bytes().to_vec(),
            ),
            "/assets/app.js" => Response::ok(
                "text/javascript; charset=utf-8",
                include_str!("../assets/app.js").as_bytes().to_vec(),
            ),
            "/assets/app.css" => Response::ok(
                "text/css; charset=utf-8",
                include_str!("../assets/app.css").as_bytes().to_vec(),
            ),
            "/assets/favicon.png" => Response::ok(
                "image/png",
                include_bytes!("../assets/favicon.png").to_vec(),
            ),
            "/api/meta" => Response::json(meta_json_with_ui_page(
                &self.doc,
                &self.book,
                &self.ui,
                self.page,
            )),
            "/epub/style.css" => Response::ok(
                "text/css; charset=utf-8",
                self.book.style.clone().into_bytes(),
            ),
            _ if path.starts_with("/epub/ch/") => self.chapter(path),
            _ if path.starts_with("/epub/img/") => self.image(path),
            _ if path.starts_with("/pdf/") => self.page_image(path),
            _ => Response::text(404, "not found"),
        }
    }

    fn chapter(&self, path: &str) -> Response {
        let Some(number) = path
            .strip_prefix("/epub/ch/")
            .and_then(|rest| rest.strip_suffix(".xhtml"))
            .and_then(|number| number.parse::<usize>().ok())
        else {
            return Response::text(404, "not found");
        };

        match self.book.chapters.get(number.saturating_sub(1)) {
            Some(chapter) if number > 0 => Response::ok(
                "application/xhtml+xml; charset=utf-8",
                chapter_xhtml(chapter, &self.book.language).into_bytes(),
            ),
            _ => Response::text(404, "not found"),
        }
    }

    fn image(&self, path: &str) -> Response {
        let Some(id) = path
            .strip_prefix("/epub/img/")
            .and_then(|rest| rest.strip_suffix(".png"))
        else {
            return Response::text(404, "not found");
        };

        match self.book.image(id) {
            Some(png) => Response::ok("image/png", png.to_vec()),
            None => Response::text(404, "not found"),
        }
    }

    fn page_image(&mut self, path: &str) -> Response {
        let Some(index) = path
            .strip_prefix("/pdf/")
            .and_then(|rest| rest.strip_suffix(".png"))
            .and_then(|number| number.parse::<u32>().ok())
        else {
            return Response::text(404, "not found");
        };

        if !self.doc.pages.iter().any(|page| page.index == index) {
            return Response::text(404, "not found");
        }
        if let Some(png) = self.pages.get(&index) {
            return Response::ok("image/png", png.clone());
        }

        let scale = self.dpi / 72.0;
        let rendered = self
            .pdf
            .page(index as usize)
            .and_then(|page| page.pixmap_color([scale, 0.0, 0.0, scale, 0.0, 0.0]))
            .and_then(|image| Image::Rgb(image).encode_png());

        match rendered {
            Ok(png) => {
                self.pages.insert(index, png.clone());
                Response::ok("image/png", png)
            }
            Err(error) => Response::text(500, format!("render failed: {error:#}")),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn serve(mut self, addr: SocketAddr) -> Result<()> {
        let listener = TcpListener::bind(addr)?;
        let port = listener.local_addr()?.port();
        println!("preview: http://{}/", listener.local_addr()?);
        std::io::stdout().flush()?;
        let registration = score2ebook_core::sessions::register(
            score2ebook_core::sessions::SessionEntry {
                pid: std::process::id(),
                port,
                url: format!("http://127.0.0.1:{port}/"),
                kind: score2ebook_core::sessions::SessionKind::Preview,
                source: Some(self.doc.source.clone()),
                started_at: score2ebook_core::sessions::now_ms(),
            },
        );
        let _registration = match registration {
            Ok(guard) => Some(guard),
            Err(error) => {
                eprintln!("s2e: could not register the session: {error:#}");
                None
            }
        };
        crate::http::serve(listener, |method, path, body| {
            self.handle(method, path, body)
        })
    }
}
