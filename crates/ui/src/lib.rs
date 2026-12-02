//! Local, read-only preview of a converted book.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener};

use anyhow::Result;
use score2ebook_core::epub::{chapter_xhtml, EpubBook, STYLE};
use score2ebook_core::model::{Document, PageKind};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::render::encode_png;
use serde_json::json;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preset {
    pub id: &'static str,
    pub label: &'static str,
    pub width: u32,
    pub height: u32,
}

/// CSS-pixel viewports for the target readers, portrait.
pub const PRESETS: &[Preset] = &[
    Preset {
        id: "6",
        label: "6\"",
        width: 536,
        height: 724,
    },
    Preset {
        id: "7",
        label: "7\"",
        width: 632,
        height: 840,
    },
    Preset {
        id: "10",
        label: "10\"",
        width: 702,
        height: 936,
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
            let (chapter, anchor, has_content) = if page.kind == PageKind::Scanned {
                (last_chapter, last_anchor.clone(), false)
            } else if let Some(&chapter) = page_chapter.get(&page.index) {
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

    let presets: Vec<_> = PRESETS
        .iter()
        .map(|preset| {
            json!({
                "id": preset.id,
                "label": preset.label,
                "width": preset.width,
                "height": preset.height,
            })
        })
        .collect();

    json!({ "pages": pages, "presets": presets })
}

pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

impl Response {
    fn ok(content_type: &'static str, body: Vec<u8>) -> Self {
        Self {
            status: 200,
            content_type,
            body,
        }
    }

    fn text(status: u16, body: impl Into<String>) -> Self {
        Self {
            status,
            content_type: "text/plain; charset=utf-8",
            body: body.into().into_bytes(),
        }
    }

    fn json(value: serde_json::Value) -> Self {
        Self::ok("application/json", value.to_string().into_bytes())
    }
}

/// A read-only two-pane preview backed by one open PDF.
pub struct Preview {
    pdf: PdfDoc,
    doc: Document,
    book: EpubBook,
    dpi: f32,
    pages: HashMap<u32, Vec<u8>>,
}

impl Preview {
    pub fn new(pdf: PdfDoc, doc: Document, book: EpubBook, dpi: f32) -> Self {
        Self {
            pdf,
            doc,
            book,
            dpi,
            pages: HashMap::new(),
        }
    }

    pub fn respond(&mut self, request_path: &str) -> Response {
        let path = request_path
            .split(['?', '#'])
            .next()
            .unwrap_or(request_path);

        match path {
            "/" => Response::ok(
                "text/html; charset=utf-8",
                include_str!("../assets/index.html").as_bytes().to_vec(),
            ),
            "/api/meta" => Response::json(meta_json(&self.doc, &self.book)),
            "/epub/style.css" => Response::ok("text/css; charset=utf-8", STYLE.as_bytes().to_vec()),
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
                chapter_xhtml(chapter).into_bytes(),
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
            .and_then(|page| page.pixmap([scale, 0.0, 0.0, scale, 0.0, 0.0]))
            .and_then(|image| encode_png(&image));

        match rendered {
            Ok(png) => {
                self.pages.insert(index, png.clone());
                Response::ok("image/png", png)
            }
            Err(error) => Response::text(500, format!("render failed: {error:#}")),
        }
    }

    pub fn serve(mut self, addr: SocketAddr) -> Result<()> {
        let listener = TcpListener::bind(addr)?;
        let local = listener.local_addr()?;
        println!("preview: http://{local}/");
        std::io::stdout().flush()?;

        for stream in listener.incoming() {
            let mut stream = match stream {
                Ok(stream) => stream,
                Err(_) => continue,
            };

            let request_line = {
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                // Drain the headers: closing with unread input resets the
                // connection and truncates the response on some clients.
                loop {
                    let mut header = String::new();
                    match reader.read_line(&mut header) {
                        Ok(0) => break,
                        Ok(_) if header == "\r\n" || header == "\n" => break,
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }
                line
            };

            let path = request_line.split_whitespace().nth(1).unwrap_or("/");
            let response = self.respond(path);
            let head = format!(
                "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                response.status,
                reason(response.status),
                response.content_type,
                response.body.len()
            );
            stream.write_all(head.as_bytes())?;
            stream.write_all(&response.body)?;
            stream.flush()?;
        }

        Ok(())
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "OK",
    }
}
