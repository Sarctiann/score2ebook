//! Editable review state: page JSON, validated region replacement, crops and
//! export. The transport lives in `http`.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use anyhow::{bail, Context, Result};
use score2ebook_core::cbz::write_cbz;
use score2ebook_core::epub::{escape, style_sheet, write_epub};
use score2ebook_core::model::{
    BlockKind, Document, FlowRef, Page as ModelPage, PageKind, Rect, Region, RegionKind,
    RegionSource, ReviewStatus,
};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{build_epub, cbz_pages, render_all, render_page_crops};
use score2ebook_core::project::{Project, Settings, UiSettings, PROJECT_VERSION};
use score2ebook_core::render::Image;
use score2ebook_core::scan;
use score2ebook_core::selection::PageSelection;
use score2ebook_core::textflow::{absorb, order, resolve_flow, FlowItem};
use serde_json::json;

use crate::http::{self, Response};
use crate::presets_json;
use crate::progress::{Detection, State};

/// HTTP page image width quality; the browser scales it down.
const PAGE_DPI: f32 = 120.0;
const MIN_REGION_PT: f32 = 4.0;
const MAX_REGIONS: usize = 200;
/// Intersection area over the smaller area at which two regions are the same
/// crop. Partial overlaps below it are allowed on purpose: two crops may each
/// keep a little of the other.
const DUPLICATE_COVERAGE: f32 = 0.8;

fn duplicate_coverage(a: Rect, b: Rect) -> f32 {
    let width = a.x1.min(b.x1) - a.x0.max(b.x0);
    let height = a.y1.min(b.y1) - a.y0.max(b.y0);
    if width <= 0.0 || height <= 0.0 {
        return 0.0;
    }
    let smaller = a.area().min(b.area());
    if smaller <= 0.0 {
        return 0.0;
    }
    (width * height) / smaller
}

pub struct Editor {
    pdf: PdfDoc,
    doc: Document,
    settings: Settings,
    project_path: Option<PathBuf>,
    out_path: Option<PathBuf>,
    settings_path: Option<PathBuf>,
    bundle_path: Option<PathBuf>,
    source_pdf: Option<PathBuf>,
    ui: UiSettings,
    /// The preferences on disk, which "Save Settings" compares against.
    saved: Settings,
    selection: Option<PageSelection>,
    revisions: HashMap<u32, u32>,
    crops: HashMap<(u32, u32, u32), Vec<u8>>,
    page_images: HashMap<u32, Vec<u8>>,
    /// Files built for the browser to download, keyed by `project` or `output`.
    downloads: HashMap<String, Download>,
    /// Where browser downloads are built; a per-session temp directory when set.
    download_dir: Option<PathBuf>,
    /// Background detection, when the book is still being processed.
    detection: Option<Arc<Detection>>,
    /// Pages not yet published by the worker.
    pending: HashSet<u32>,
}

struct Download {
    path: PathBuf,
    mime: &'static str,
    name: String,
}

impl Editor {
    pub fn new(
        pdf: PdfDoc,
        mut doc: Document,
        settings: Settings,
        project_path: Option<PathBuf>,
        out_path: Option<PathBuf>,
    ) -> Self {
        score2ebook_core::project::normalize_block_ids(&mut doc);
        let settings_path = score2ebook_core::project::settings_path();
        let saved = settings_path
            .as_deref()
            .map_or_else(Settings::default, score2ebook_core::project::load_settings);
        Self {
            pdf,
            doc,
            settings,
            project_path,
            out_path,
            settings_path,
            bundle_path: None,
            source_pdf: None,
            ui: UiSettings::default(),
            saved,
            selection: None,
            revisions: HashMap::new(),
            crops: HashMap::new(),
            page_images: HashMap::new(),
            downloads: HashMap::new(),
            download_dir: None,
            detection: None,
            pending: HashSet::new(),
        }
    }

    pub fn with_selection(mut self, selection: Option<PageSelection>) -> Self {
        self.selection = selection;
        self
    }

    pub fn with_bundle(mut self, path: PathBuf, source_pdf: PathBuf) -> Self {
        self.bundle_path = Some(path);
        self.source_pdf = Some(source_pdf);
        self
    }

    /// Downloads are built here so the browser never leaves files next to the
    /// user's book.
    pub fn with_download_dir(mut self, path: PathBuf) -> Self {
        self.download_dir = Some(path);
        self
    }

    pub fn with_ui(mut self, ui: UiSettings) -> Self {
        self.ui = ui;
        self
    }

    /// Follows a background detection: every current page starts pending.
    pub fn with_detection(self, detection: Arc<Detection>) -> Self {
        self.with_detection_opt(Some(detection))
    }

    /// Same as `with_detection`, for an optional worker.
    pub fn with_detection_opt(mut self, detection: Option<Arc<Detection>>) -> Self {
        if detection.is_some() {
            self.pending = self.doc.pages.iter().map(|page| page.index).collect();
        }
        self.detection = detection;
        self
    }

    fn detecting(&self) -> bool {
        self.detection
            .as_ref()
            .is_some_and(|detection| detection.state() == State::Detecting)
    }

    /// Moves pages published by the worker into the document, and the final
    /// document once detection ends.
    fn drain_detection(&mut self) {
        let Some(detection) = self.detection.clone() else {
            return;
        };
        for page in detection.take_pages() {
            let index = page.index;
            if let Some(slot) = self
                .doc
                .pages
                .iter_mut()
                .find(|candidate| candidate.index == index)
            {
                *slot = page;
            } else {
                self.doc.pages.push(page);
                self.doc.pages.sort_by_key(|page| page.index);
            }
            self.pending.remove(&index);
        }
        if let Some(mut doc) = detection.take_final() {
            // The pipeline returns a bare document; the session's title and
            // source still belong to this project.
            doc.meta = self.doc.meta.clone();
            doc.source = self.doc.source.clone();
            self.doc = doc;
            self.pending.clear();
            let _ = self.save_project();
        }
    }

    /// Overrides where "Save Settings" writes the preferences.
    pub fn with_settings_path(mut self, path: PathBuf) -> Self {
        self.saved = score2ebook_core::project::load_settings(&path);
        self.settings_path = Some(path);
        self
    }

    pub fn respond(&mut self, method: &str, request_path: &str, body: &[u8]) -> Response {
        self.drain_detection();
        if method != "GET" && self.detecting() {
            return Response::text(409, "detection is still running");
        }
        if method == "GET" {
            if request_path == "/api/display" {
                return Response::json(crate::display::list());
            }
            if let Some(query) = request_path.strip_prefix("/api/display?") {
                return Response::json(crate::display::lookup(query));
            }
        }
        let path = request_path
            .split(['?', '#'])
            .next()
            .unwrap_or(request_path);

        match (method, path) {
            ("GET", "/") | ("GET", "/edit") => Response::ok(
                "text/html; charset=utf-8",
                include_str!("../assets/app.html").as_bytes().to_vec(),
            ),
            ("GET", "/assets/app.js") => Response::ok(
                "text/javascript; charset=utf-8",
                include_str!("../assets/app.js").as_bytes().to_vec(),
            ),
            ("GET", "/assets/app.css") => Response::ok(
                "text/css; charset=utf-8",
                include_str!("../assets/app.css").as_bytes().to_vec(),
            ),
            ("GET", "/assets/favicon.png") => Response::ok(
                "image/png",
                include_bytes!("../assets/favicon.png").to_vec(),
            ),
            ("GET", "/epub/style.css") => Response::ok(
                "text/css; charset=utf-8",
                style_sheet(&self.settings.text).into_bytes(),
            ),
            ("GET", "/api/meta") => Response::json(self.meta()),
            ("GET", "/api/review") => Response::json(self.review_list()),
            ("PUT", "/api/settings") => self.set_settings(body),
            ("PUT", "/api/ui") => self.set_ui(body),
            ("POST", "/api/settings/save") => self.save_preferences(),
            ("POST", "/api/save") => self.save_now(body),
            ("POST", "/api/detect") => self.detect(),
            ("POST", "/api/export") => self.export(body),
            ("GET", "/download/project") => self.download("project"),
            ("GET", "/download/output") => self.download("output"),
            _ if path.starts_with("/api/page/") => self.page_route(method, path, body),
            _ if path.starts_with("/pdf/") => self.page_image(path),
            _ => Response::text(404, "not found"),
        }
    }

    fn page_route(&mut self, method: &str, path: &str, body: &[u8]) -> Response {
        let Some(route) = PageRoute::parse(path) else {
            return Response::text(404, "not found");
        };
        if self.pending.contains(&route.index()) {
            return Response::text(409, "page not detected yet");
        }

        match (method, route) {
            ("GET", PageRoute::Page(index)) => self.page_json(index),
            ("GET", PageRoute::Preview(index)) => self.page_preview(index),
            ("PUT", PageRoute::Regions(index)) => self.set_regions(index, body),
            ("PUT", PageRoute::Text(index)) => self.set_text(index, body),
            ("PUT", PageRoute::Review(index)) => self.set_review(index, body),
            ("PUT", PageRoute::Flow(index)) => self.set_flow(index, body),
            ("GET", PageRoute::Crop(index, id)) => self.crop(index, id),
            _ => Response::text(405, "method not allowed"),
        }
    }

    fn meta(&self) -> serde_json::Value {
        let pages: Vec<_> = self
            .doc
            .pages
            .iter()
            .map(|page| {
                json!({
                    "page": page.index,
                    "kind": page.kind,
                    "regions": page.regions.len(),
                    "revision": self.revision(page.index),
                    "findings": page.findings.len(),
                    "review": page.review,
                    "ready": !self.pending.contains(&page.index),
                })
            })
            .collect();

        let unresolved = self
            .doc
            .pages
            .iter()
            .filter(|page| !page.findings.is_empty() && page.review != ReviewStatus::Resolved)
            .count();

        let progress = self.detection.as_ref().map(|detection| {
            json!({
                "done": detection.done(),
                "total": detection.total(),
                "state": match detection.state() {
                    State::Detecting => "detecting",
                    State::Ready => "ready",
                    State::Failed => "failed",
                },
                "error": detection.error(),
            })
        });

        json!({
            "version": env!("S2E_VERSION"),
            "progress": progress,
            "read_only": self.detecting(),
            "pages": pages,
            "unresolved": unresolved,
            "presets": presets_json(),
            "settings": self.settings,
            "saved_settings": self.saved,
            "ui": self.ui,
            "bundle": self.bundle_path.as_ref().map(|path| path.display().to_string()),
            "source": self.doc.source.clone(),
            "project": self.project_path.as_ref().map(|path| path.display().to_string()),
            "output": self.out_path.as_ref().map(|path| path.display().to_string()),
            "settings_path": self.settings_path.as_ref().map(|path| path.display().to_string()),
            "editor": true,
        })
    }

    fn page_json(&self, index: u32) -> Response {
        let Ok(page) = self.page(index) else {
            return Response::text(404, "page not loaded");
        };

        let order: Vec<usize> = (0..page.text.len()).collect();
        let flow: Vec<FlowRef> =
            resolve_flow(&page.text, &page.regions, &order, page.flow.as_deref())
                .into_iter()
                .map(|item| match item {
                    FlowItem::Text { block } => FlowRef::Text {
                        block: page.text[block].id,
                    },
                    FlowItem::Figure { region } => FlowRef::Region {
                        region: page.regions[region].id,
                    },
                })
                .collect();

        Response::json(json!({
            "page": page.index,
            "size": page.size,
            "kind": page.kind,
            "columns": page.columns,
            "systems": page.systems,
            "regions": page.regions,
            "text": page.text,
            "absorbed": page.absorbed,
            "findings": page.findings,
            "review": page.review,
            "flow": flow,
            "revision": self.revision(page.index),
        }))
    }

    fn review_list(&self) -> serde_json::Value {
        serde_json::Value::Array(
            self.doc
                .pages
                .iter()
                .filter(|page| !page.findings.is_empty())
                .map(review_entry)
                .collect(),
        )
    }

    fn set_review(&mut self, index: u32, body: &[u8]) -> Response {
        let value: serde_json::Value = match serde_json::from_slice(body) {
            Ok(value) => value,
            Err(error) => return Response::text(400, format!("invalid review status: {error}")),
        };
        let status: ReviewStatus = match serde_json::from_value(
            value
                .get("status")
                .cloned()
                .unwrap_or(serde_json::Value::Null),
        ) {
            Ok(status) => status,
            Err(error) => return Response::text(400, format!("invalid review status: {error}")),
        };

        let Ok(page) = self.page_mut(index) else {
            return Response::text(404, "page not loaded");
        };
        if page.findings.is_empty() {
            return Response::text(404, "page has no findings");
        }
        page.review = status;
        if let Err(error) = self.save_project() {
            return Response::text(500, format!("saving the project: {error:#}"));
        }
        let Ok(page) = self.page(index) else {
            return Response::text(404, "page not loaded");
        };
        Response::json(review_entry(page))
    }

    fn set_flow(&mut self, index: u32, body: &[u8]) -> Response {
        let value: serde_json::Value = match serde_json::from_slice(body) {
            Ok(value) => value,
            Err(error) => return Response::text(400, format!("invalid flow: {error}")),
        };
        let refs: Vec<FlowRef> = match serde_json::from_value(
            value
                .get("flow")
                .cloned()
                .unwrap_or(serde_json::Value::Null),
        ) {
            Ok(refs) => refs,
            Err(error) => return Response::text(400, format!("invalid flow: {error}")),
        };

        let Ok(page) = self.page_mut(index) else {
            return Response::text(404, "page not loaded");
        };
        let text_ids: HashSet<u32> = page.text.iter().map(|block| block.id).collect();
        let region_ids: HashSet<u32> = page.regions.iter().map(|region| region.id).collect();
        let mut seen = HashSet::new();
        for reference in &refs {
            let (known, key) = match reference {
                FlowRef::Text { block } => (text_ids.contains(block), format!("text:{block}")),
                FlowRef::Region { region } => {
                    (region_ids.contains(region), format!("region:{region}"))
                }
            };
            if !known {
                return Response::text(400, format!("flow ref not found: {key}"));
            }
            if !seen.insert(key.clone()) {
                return Response::text(400, format!("duplicate flow ref: {key}"));
            }
        }
        page.flow = Some(refs);

        if let Err(error) = self.save_project() {
            return Response::text(500, format!("saving the project: {error:#}"));
        }
        self.page_json(index)
    }

    fn page_preview(&self, index: u32) -> Response {
        let Ok(page) = self.page(index) else {
            return Response::text(404, "page not loaded");
        };
        let revision = self.revision(index);
        let order: Vec<usize> = (0..page.text.len()).collect();
        let flow = resolve_flow(&page.text, &page.regions, &order, page.flow.as_deref());
        let mut body = String::new();
        let mut in_list = false;

        for item in flow {
            match item {
                FlowItem::Text { block: block_index } => {
                    let block = &page.text[block_index];
                    let flow_id = block.id;

                    if block.kind == BlockKind::ListItem {
                        if !in_list {
                            body.push_str("    <ul>\n");
                            in_list = true;
                        }
                        body.push_str(&format!(
                            "    <li data-block=\"{block_index}\" data-flow-block=\"{flow_id}\">{}</li>\n",
                            escape(&block.text)
                        ));
                        continue;
                    }

                    if in_list {
                        body.push_str("    </ul>\n");
                        in_list = false;
                    }

                    let text = escape(&block.text);
                    match block.kind {
                        BlockKind::Heading => {
                            body.push_str(&format!(
                                "    <h2 data-block=\"{block_index}\" data-flow-block=\"{flow_id}\">{text}</h2>\n"
                            ));
                        }
                        BlockKind::Subheading => {
                            body.push_str(&format!(
                                "    <h3 data-block=\"{block_index}\" data-flow-block=\"{flow_id}\">{text}</h3>\n"
                            ));
                        }
                        BlockKind::Caption => {
                            body.push_str(&format!(
                                "    <p class=\"caption\" data-block=\"{block_index}\" data-flow-block=\"{flow_id}\">{text}</p>\n"
                            ));
                        }
                        BlockKind::Note => {
                            body.push_str(&format!(
                                "    <aside class=\"note\" data-block=\"{block_index}\" data-flow-block=\"{flow_id}\">{text}</aside>\n"
                            ));
                        }
                        BlockKind::Footnote => {
                            body.push_str(&format!(
                                "    <p class=\"footnote\" data-block=\"{block_index}\" data-flow-block=\"{flow_id}\">{text}</p>\n"
                            ));
                        }
                        BlockKind::RunningHeader => {}
                        _ => body.push_str(&format!(
                            "    <p data-block=\"{block_index}\" data-flow-block=\"{flow_id}\">{text}</p>\n"
                        )),
                    }
                }
                FlowItem::Figure { region } => {
                    if in_list {
                        body.push_str("    </ul>\n");
                        in_list = false;
                    }
                    let region = &page.regions[region];
                    let alt = if region.kind == score2ebook_core::model::RegionKind::Figure {
                        "Figura"
                    } else {
                        "Sistema musical"
                    };
                    body.push_str(&format!(
                        "    <p data-region=\"{}\"><img src=\"/api/page/{index}/regions/{}.png?rev={revision}\" alt=\"{alt}\"/></p>\n",
                        region.id, region.id
                    ));
                }
            }
        }

        if in_list {
            body.push_str("    </ul>\n");
        }

        let xhtml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <html xmlns=\"http://www.w3.org/1999/xhtml\" lang=\"es\">\n\
               <head><title>{}</title><link rel=\"stylesheet\" type=\"text/css\" href=\"/epub/style.css\"/></head>\n\
               <body>\n{body}  </body>\n\
             </html>\n",
            escape(&self.doc.meta.title)
        );
        Response::ok("application/xhtml+xml; charset=utf-8", xhtml.into_bytes())
    }

    fn set_regions(&mut self, index: u32, body: &[u8]) -> Response {
        let mut incoming: Vec<Region> = match serde_json::from_slice(body) {
            Ok(regions) => regions,
            Err(error) => return Response::text(400, format!("invalid regions: {error}")),
        };

        let saved = {
            let Ok(page) = self.page_mut(index) else {
                return Response::text(404, "page not loaded");
            };

            let mut next_id = page
                .regions
                .iter()
                .map(|region| region.id)
                .max()
                .unwrap_or(0)
                + 1;
            for region in &mut incoming {
                if region.id == 0 {
                    region.id = next_id;
                    next_id += 1;
                }
            }

            for region in &incoming {
                if let Some(angle) = region.angle_deg {
                    if !angle.is_finite() || angle.abs() > 15.0 {
                        return Response::text(400, "the crop angle is out of range");
                    }
                }
            }

            if let Err(error) = validate_regions(page, &incoming) {
                return Response::text(400, error.to_string());
            }

            let existing: HashMap<u32, (RegionSource, RegionKind, Vec<u32>, Option<String>)> = page
                .regions
                .iter()
                .map(|region| {
                    (
                        region.id,
                        (
                            region.source,
                            region.kind,
                            region.system_ids.clone(),
                            region.caption.clone(),
                        ),
                    )
                })
                .collect();

            for region in &mut incoming {
                match existing.get(&region.id) {
                    Some((source, kind, systems, caption)) => {
                        region.source = if *source == RegionSource::Manual {
                            RegionSource::Manual
                        } else {
                            RegionSource::Edited
                        };
                        region.kind = *kind;
                        region.system_ids = systems.clone();
                        region.caption = caption.clone();
                    }
                    None => {
                        region.source = RegionSource::Manual;
                        region.system_ids.clear();
                        region.caption = None;
                    }
                }
            }

            page.regions = incoming;

            // A region owns the text it covers: rebuild the split from the kept
            // and absorbed blocks so a new figure takes effect and a removed one
            // gives its text back. Absorbed blocks were appended after the kept
            // ones, so restore the reading order before splitting them again or
            // released text lands after everything that used to follow it.
            let mut blocks = std::mem::take(&mut page.text);
            blocks.extend(std::mem::take(&mut page.absorbed));
            let order = order(&blocks, &page.columns);
            let blocks: Vec<_> = order
                .into_iter()
                .map(|index| blocks[index].clone())
                .collect();
            let (kept, dropped) = absorb(blocks, &page.regions);
            page.text = kept;
            page.absorbed_blocks = dropped.len() as u32;
            page.absorbed = dropped;

            if let Some(flow) = page.flow.take() {
                let text_ids: HashSet<u32> = page.text.iter().map(|block| block.id).collect();
                let region_ids: HashSet<u32> =
                    page.regions.iter().map(|region| region.id).collect();
                page.flow = Some(
                    flow.into_iter()
                        .filter(|item| match item {
                            FlowRef::Text { block } => text_ids.contains(block),
                            FlowRef::Region { region } => region_ids.contains(region),
                        })
                        .collect(),
                );
            }

            page.regions.clone()
        };

        self.bump_revision(index);
        if let Err(error) = self.save_project() {
            return Response::text(500, format!("saving the project: {error:#}"));
        }

        Response::json(json!({
            "regions": saved,
            "revision": self.revision(index),
        }))
    }

    fn crop(&mut self, index: u32, id: u32) -> Response {
        let Ok(page) = self.page(index) else {
            return Response::text(404, "page not loaded");
        };
        let Some(position) = page.regions.iter().position(|region| region.id == id) else {
            return Response::text(404, "region not found");
        };

        let revision = self.revision(index);
        let key = (index, id, revision);
        if let Some(png) = self.crops.get(&key) {
            return Response::ok("image/png", png.clone());
        }

        let rendered = (|| -> Result<Vec<u8>> {
            let page = self.page(index)?;
            let images = render_page_crops(&self.pdf, page, &self.settings.to_options())?;
            let image = images
                .get(position)
                .ok_or_else(|| anyhow::anyhow!("missing crop"))?;
            image.encode_png()
        })();

        match rendered {
            Ok(png) => {
                self.crops.insert(key, png.clone());
                Response::ok("image/png", png)
            }
            Err(error) => Response::text(500, format!("render failed: {error:#}")),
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
        if let Some(png) = self.page_images.get(&index) {
            return Response::ok("image/png", png.clone());
        }

        let rendered = (|| -> Result<Vec<u8>> {
            let page = self.page(index)?;
            let image = if page.kind == PageKind::Scanned {
                let dpi = scan::image_dpi(&self.pdf, index as usize)?;
                Image::Rgb(scan::deskewed_raster_color(
                    &self.pdf,
                    index as usize,
                    dpi,
                    page.skew_deg,
                )?)
            } else {
                let scale = PAGE_DPI / 72.0;
                Image::Rgb(
                    self.pdf
                        .page(index as usize)?
                        .pixmap_color([scale, 0.0, 0.0, scale, 0.0, 0.0])?,
                )
            };
            image.encode_png()
        })();

        match rendered {
            Ok(png) => {
                self.page_images.insert(index, png.clone());
                Response::ok("image/png", png)
            }
            Err(error) => Response::text(500, format!("render failed: {error:#}")),
        }
    }

    fn set_text(&mut self, index: u32, body: &[u8]) -> Response {
        let texts: Vec<String> = match serde_json::from_slice(body) {
            Ok(texts) => texts,
            Err(error) => return Response::text(400, format!("invalid text: {error}")),
        };

        let Ok(page) = self.page_mut(index) else {
            return Response::text(404, "page not loaded");
        };
        if texts.len() != page.text.len() {
            return Response::text(
                400,
                format!("expected {} texts, got {}", page.text.len(), texts.len()),
            );
        }
        for (block, text) in page.text.iter_mut().zip(texts) {
            block.text = text;
        }

        self.bump_revision(index);
        if let Err(error) = self.save_project() {
            return Response::text(500, format!("saving the project: {error:#}"));
        }
        self.page_json(index)
    }

    fn set_ui(&mut self, body: &[u8]) -> Response {
        let ui: UiSettings = match serde_json::from_slice(body) {
            Ok(ui) => ui,
            Err(error) => return Response::text(400, format!("invalid ui settings: {error}")),
        };
        if !matches!(
            ui.orientation.as_deref(),
            None | Some("portrait") | Some("landscape")
        ) {
            return Response::text(400, "orientation must be portrait or landscape");
        }
        if !matches!(
            ui.reading_theme.as_deref(),
            None | Some("light") | Some("dark")
        ) {
            return Response::text(400, "reading theme must be light or dark");
        }
        if let Some(size) = ui.font_size {
            if !(12..=32).contains(&size) {
                return Response::text(400, "font size must be 12..32");
            }
        }
        if let Some(preset) = &ui.preset {
            if !crate::PRESETS
                .iter()
                .any(|known| known.id == preset.as_str())
            {
                return Response::text(400, format!("unknown preset {preset:?}"));
            }
        }
        self.ui = ui;
        if let Err(error) = self.save_project() {
            return Response::text(500, format!("saving the project: {error:#}"));
        }
        Response::json(json!({ "ui": self.ui }))
    }

    fn set_settings(&mut self, body: &[u8]) -> Response {
        let settings: Settings = match serde_json::from_slice(body) {
            Ok(settings) => settings,
            Err(error) => return Response::text(400, format!("invalid settings: {error}")),
        };
        if !(200..=4000).contains(&settings.target_width_px) {
            return Response::text(400, "target width must be 200..4000");
        }
        if !(72.0..=600.0).contains(&settings.dpi) {
            return Response::text(400, "dpi must be 72..600");
        }
        if !(400..=5000).contains(&settings.screen_px_height) {
            return Response::text(400, "screen height must be 400..5000");
        }
        let text = &settings.text;
        if !(1.0..=2.0).contains(&text.line_height) {
            return Response::text(400, "line height must be 1.0..2.0");
        }
        for (name, entry) in [
            ("h2", &text.h2),
            ("h3", &text.h3),
            ("note", &text.note),
            ("footnote", &text.footnote),
            ("caption", &text.caption),
        ] {
            if !(0.6..=2.0).contains(&entry.size) {
                return Response::text(400, format!("{name} size must be 0.6..2.0"));
            }
            if !is_hex_color(&entry.color) {
                return Response::text(400, format!("{name} colour must be #rrggbb"));
            }
        }
        if !(10.0..=100.0).contains(&text.divider.width) {
            return Response::text(400, "divider width must be 10..100");
        }
        if !(0.5..=8.0).contains(&text.divider.weight) {
            return Response::text(400, "divider weight must be 0.5..8");
        }
        if !is_hex_color(&text.divider.color) {
            return Response::text(400, "divider colour must be #rrggbb");
        }

        self.settings = settings;
        let pages: Vec<u32> = self.doc.pages.iter().map(|page| page.index).collect();
        for index in pages {
            self.bump_revision(index);
        }
        if let Err(error) = self.save_project() {
            return Response::text(500, format!("saving the project: {error:#}"));
        }
        Response::json(json!({ "settings": self.settings }))
    }

    fn detect(&mut self) -> Response {
        let path = self.source_pdf.clone().or_else(|| {
            let path = PathBuf::from(&self.doc.source);
            path.is_file().then_some(path)
        });
        let Some(path) = path else {
            return Response::text(400, "there is no source PDF to re-detect");
        };
        let options = self.settings.to_options();
        let mut doc = match score2ebook_core::pipeline::skeleton_document(
            &self.pdf,
            self.selection.as_ref(),
        ) {
            Ok(doc) => doc,
            Err(error) => return Response::text(500, format!("detection failed: {error:#}")),
        };
        doc.meta = self.doc.meta.clone();
        doc.source = self.doc.source.clone();

        let total = doc.pages.len();
        self.doc = doc;
        self.revisions.clear();
        self.crops.clear();
        self.page_images.clear();
        self.pending = self.doc.pages.iter().map(|page| page.index).collect();
        self.detection = Some(Detection::start(
            path,
            options,
            self.selection.clone(),
            total,
        ));
        Response::json(self.meta())
    }

    fn export(&mut self, body: &[u8]) -> Response {
        if flag_from_body(body, "download") {
            let format = text_from_body(body, "format").unwrap_or_else(|| "epub".to_owned());
            let extension = if format.eq_ignore_ascii_case("cbz") {
                "cbz"
            } else {
                "epub"
            };
            let out_path =
                self.download_dir()
                    .join(format!("{}.{}", self.download_stem(), extension));
            let started = Instant::now();
            if let Err(error) = self.save_project().and_then(|()| self.write_bundle()) {
                return Response::text(500, format!("saving the project: {error:#}"));
            }
            if let Err(error) = self.render_to(&out_path) {
                return Response::text(500, format!("export failed: {error:#}"));
            }
            let name = file_name(&out_path);
            let mime = if extension == "cbz" {
                "application/vnd.comicbook+zip"
            } else {
                "application/epub+zip"
            };
            self.downloads.insert(
                "output".to_owned(),
                Download {
                    path: out_path.clone(),
                    mime,
                    name: name.clone(),
                },
            );
            return Response::json(json!({
                "output": out_path.display().to_string(),
                "download": "/download/output",
                "name": name,
                "elapsed_ms": started.elapsed().as_millis(),
                "unresolved": self.unresolved(),
            }));
        }

        match path_from_body(body, "output") {
            Ok(Some(path)) => self.out_path = Some(path),
            Ok(None) => {}
            Err(error) => return Response::text(400, error),
        }
        let Some(out_path) = self.out_path.clone() else {
            return Response::text(400, "choose an output path");
        };
        let started = Instant::now();
        if let Err(error) = self.save_project().and_then(|()| self.write_bundle()) {
            return Response::text(500, format!("saving the project: {error:#}"));
        }
        match self.render_to(&out_path) {
            Ok(()) => {
                if let Err(error) = self.save_project() {
                    return Response::text(500, format!("saving the project: {error:#}"));
                }
                Response::json(json!({
                    "output": out_path.display().to_string(),
                    "elapsed_ms": started.elapsed().as_millis(),
                    "unresolved": self.unresolved(),
                }))
            }
            Err(error) => Response::text(500, format!("export failed: {error:#}")),
        }
    }

    fn render_to(&self, out_path: &Path) -> Result<()> {
        let options = self.settings.to_options();
        let crops = render_all(&self.pdf, &self.doc, &options)?;
        let is_cbz = out_path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("cbz"));

        if is_cbz {
            let images = cbz_pages(&self.doc, &crops)?;
            write_cbz(&images, out_path)?;
        } else {
            let mut book = build_epub(&self.doc, &crops)?;
            book.style = style_sheet(&self.settings.text);
            write_epub(&book, out_path)?;
        }
        Ok(())
    }

    fn unresolved(&self) -> usize {
        self.doc
            .pages
            .iter()
            .filter(|page| !page.findings.is_empty() && page.review != ReviewStatus::Resolved)
            .count()
    }

    fn download(&self, kind: &str) -> Response {
        let Some(download) = self.downloads.get(kind) else {
            return Response::text(404, "nothing to download yet");
        };
        match std::fs::read(&download.path) {
            Ok(bytes) => Response::attachment(download.mime, download.name.clone(), bytes),
            Err(error) => {
                Response::text(500, format!("reading {}: {error}", download.path.display()))
            }
        }
    }

    fn download_dir(&self) -> PathBuf {
        if let Some(dir) = &self.download_dir {
            return dir.clone();
        }
        let path = self
            .bundle_path
            .as_deref()
            .unwrap_or_else(|| Path::new(&self.doc.source));
        path.parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map_or_else(
                || std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
                Path::to_path_buf,
            )
    }

    fn download_stem(&self) -> String {
        self.bundle_path
            .as_deref()
            .unwrap_or_else(|| Path::new(&self.doc.source))
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("book")
            .to_owned()
    }

    pub fn serve(mut self, addr: SocketAddr) -> Result<()> {
        let listener = TcpListener::bind(addr)?;
        println!("edit: http://{}/", listener.local_addr()?);
        std::io::stdout().flush()?;
        http::serve(listener, |method, path, body| {
            self.respond(method, path, body)
        })
    }

    fn page(&self, index: u32) -> Result<&ModelPage> {
        self.doc
            .pages
            .iter()
            .find(|page| page.index == index)
            .ok_or_else(|| anyhow::anyhow!("page {index} is not loaded"))
    }

    fn page_mut(&mut self, index: u32) -> Result<&mut ModelPage> {
        self.doc
            .pages
            .iter_mut()
            .find(|page| page.index == index)
            .ok_or_else(|| anyhow::anyhow!("page {index} is not loaded"))
    }

    fn revision(&self, index: u32) -> u32 {
        self.revisions.get(&index).copied().unwrap_or(0)
    }

    fn bump_revision(&mut self, index: u32) {
        *self.revisions.entry(index).or_insert(0) += 1;
        self.crops.retain(|(page, _, _), _| *page != index);
    }

    fn save_now(&mut self, body: &[u8]) -> Response {
        let bundle = match path_from_body(body, "bundle") {
            Ok(path) => path,
            Err(error) => return Response::text(400, error),
        };
        if let Some(bundle) = bundle {
            let source = self.source_path();
            if let Err(error) = self.write_bundle_to(&bundle) {
                return Response::text(500, format!("saving the bundle: {error:#}"));
            }
            self.bundle_path = Some(bundle.clone());
            if self.source_pdf.is_none() {
                self.source_pdf = source;
            }
            return Response::json(json!({ "path": bundle.display().to_string() }));
        }

        if flag_from_body(body, "download") {
            let (path, name) = match self.save_download() {
                Ok(download) => download,
                Err(error) => return Response::text(500, format!("saving the project: {error:#}")),
            };
            self.downloads.insert(
                "project".to_owned(),
                Download {
                    path,
                    mime: "application/zip",
                    name: name.clone(),
                },
            );
            return Response::json(json!({
                "download": "/download/project",
                "name": name,
            }));
        }

        match path_from_body(body, "project") {
            Ok(Some(path)) => self.project_path = Some(path),
            Ok(None) => {}
            Err(error) => return Response::text(400, error),
        }
        if self.project_path.is_none() && self.bundle_path.is_none() {
            return Response::text(400, "choose a project path");
        }
        match self.save_project().and_then(|()| self.write_bundle()) {
            Ok(()) => {
                let path = self
                    .bundle_path
                    .as_ref()
                    .or(self.project_path.as_ref())
                    .map(|path| path.display().to_string())
                    .unwrap_or_default();
                Response::json(json!({ "path": path }))
            }
            Err(error) => Response::text(500, format!("saving the project: {error:#}")),
        }
    }

    /// Builds the portable project the browser downloads: the bundle itself
    /// when the session came from one, or a fresh bundle around the source PDF.
    fn save_download(&self) -> Result<(PathBuf, String)> {
        if let Some(bundle) = &self.bundle_path {
            self.save_project()?;
            self.write_bundle()?;
            return Ok((bundle.clone(), file_name(bundle)));
        }

        let path = self
            .download_dir()
            .join(format!("{}.S2E", self.download_stem()));
        self.write_bundle_to(&path)?;
        let name = file_name(&path);
        Ok((path, name))
    }

    fn write_bundle(&self) -> Result<()> {
        match &self.bundle_path {
            Some(bundle) => self.write_bundle_to(bundle),
            None => Ok(()),
        }
    }

    fn write_bundle_to(&self, bundle: &Path) -> Result<()> {
        let source = self
            .source_path()
            .ok_or_else(|| anyhow::anyhow!("the session has no source PDF"))?;
        let pdf =
            std::fs::read(&source).with_context(|| format!("reading {}", source.display()))?;
        let project = Project {
            version: PROJECT_VERSION,
            doc: self.doc.clone(),
            settings: self.settings.clone(),
            ui: self.ui.clone(),
        };
        score2ebook_core::bundle::write_bundle(bundle, &pdf, &project)
    }

    fn source_path(&self) -> Option<PathBuf> {
        self.source_pdf.clone().or_else(|| {
            let path = Path::new(&self.doc.source);
            path.is_file().then(|| path.to_path_buf())
        })
    }

    fn save_preferences(&mut self) -> Response {
        let Some(path) = self.settings_path.clone() else {
            return Response::text(500, "no preferences path");
        };
        match score2ebook_core::project::save_settings(&path, &self.settings) {
            Ok(()) => {
                self.saved = self.settings.clone();
                Response::json(json!({
                    "path": path.display().to_string(),
                    "saved_settings": self.saved,
                }))
            }
            Err(error) => Response::text(500, format!("saving preferences: {error:#}")),
        }
    }

    fn save_project(&self) -> Result<()> {
        let Some(path) = &self.project_path else {
            return Ok(());
        };
        Project {
            version: PROJECT_VERSION,
            doc: self.doc.clone(),
            settings: self.settings.clone(),
            ui: self.ui.clone(),
        }
        .save(path)
    }
}

fn flag_from_body(body: &[u8], key: &str) -> bool {
    serde_json::from_slice::<serde_json::Value>(body)
        .ok()
        .and_then(|value| value.get(key).and_then(serde_json::Value::as_bool))
        .unwrap_or(false)
}

fn text_from_body(body: &[u8], key: &str) -> Option<String> {
    serde_json::from_slice::<serde_json::Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get(key)
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("download")
        .to_owned()
}

fn path_from_body(body: &[u8], key: &str) -> std::result::Result<Option<PathBuf>, String> {
    if body.is_empty() {
        return Ok(None);
    }
    let value: serde_json::Value =
        serde_json::from_slice(body).map_err(|error| format!("invalid JSON: {error}"))?;
    match value.get(key) {
        Some(serde_json::Value::String(path)) if !path.is_empty() => Ok(Some(PathBuf::from(path))),
        _ => Ok(None),
    }
}

fn review_entry(page: &ModelPage) -> serde_json::Value {
    json!({
        "page": page.index,
        "status": page.review,
        "findings": page.findings,
    })
}

enum PageRoute {
    Page(u32),
    Preview(u32),
    Regions(u32),
    Text(u32),
    Review(u32),
    Flow(u32),
    Crop(u32, u32),
}

impl PageRoute {
    fn index(&self) -> u32 {
        match self {
            Self::Page(index)
            | Self::Preview(index)
            | Self::Regions(index)
            | Self::Text(index)
            | Self::Review(index)
            | Self::Flow(index)
            | Self::Crop(index, _) => *index,
        }
    }

    fn parse(path: &str) -> Option<Self> {
        let rest = path.strip_prefix("/api/page/")?;
        let mut parts = rest.split('/');
        let index = parts.next()?.parse().ok()?;

        match parts.next() {
            None => Some(Self::Page(index)),
            Some("preview") => Some(Self::Preview(index)),
            Some("text") => Some(Self::Text(index)),
            Some("review") => Some(Self::Review(index)),
            Some("flow") => Some(Self::Flow(index)),
            Some("regions") => match parts.next() {
                None => Some(Self::Regions(index)),
                Some(file) => {
                    let id = file.strip_suffix(".png")?.parse().ok()?;
                    Some(Self::Crop(index, id))
                }
            },
            _ => None,
        }
    }
}

fn is_hex_color(value: &str) -> bool {
    let Some(hex) = value.strip_prefix('#') else {
        return false;
    };
    hex.len() == 6 && hex.chars().all(|ch| ch.is_ascii_hexdigit())
}

fn validate_regions(page: &ModelPage, regions: &[Region]) -> Result<()> {
    if regions.len() > MAX_REGIONS {
        bail!("too many regions ({})", regions.len());
    }

    let mut ids = HashSet::new();
    for region in regions {
        if region.id == 0 {
            bail!("region ids must be positive");
        }
        if !ids.insert(region.id) {
            bail!("duplicate region id {}", region.id);
        }
        if region.rect.width() < MIN_REGION_PT || region.rect.height() < MIN_REGION_PT {
            bail!("region {} is smaller than {MIN_REGION_PT} pt", region.id);
        }
        if region.rect.x0 < 0.0
            || region.rect.y0 < 0.0
            || region.rect.x1 > page.size.0
            || region.rect.y1 > page.size.1
        {
            bail!("region {} leaves the page", region.id);
        }
    }

    for (index, region) in regions.iter().enumerate() {
        for other in &regions[index + 1..] {
            if duplicate_coverage(region.rect, other.rect) >= DUPLICATE_COVERAGE {
                bail!("region {} duplicates region {}", other.id, region.id);
            }
        }
    }
    Ok(())
}
