//! Editable review state: page JSON, validated region replacement, crops and
//! export. The transport lives in `http`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

use anyhow::{bail, Result};
#[cfg(not(target_arch = "wasm32"))]
use anyhow::Context;
#[cfg(not(target_arch = "wasm32"))]
#[allow(unused_imports)]
use score2ebook_core::cbz::write_cbz;
use score2ebook_core::edit::Edit;
use score2ebook_core::epub::{escape, style_sheet};
#[cfg(not(target_arch = "wasm32"))]
#[allow(unused_imports)]
use score2ebook_core::epub::write_epub;
use score2ebook_core::model::{
    BlockKind, Document, FindingKind, FlowRef, Page as ModelPage, PageKind,
    PageTranslation, PageTranslationStatus, Rect, Region, RegionKind, RegionSource,
    ReviewStatus, TextTranslation,
};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{
    build_epub, cbz_pages, figure_alt, render_all, render_page_crops,
};
use score2ebook_core::project::{
    is_language_tag, DetectionMode, PageHistory, Project, Settings, TranslationInfo,
    TranslationStatus, UiSettings, PROJECT_VERSION,
};
use score2ebook_core::series::{MergeConflict, MergeOptions, SeriesInfo, SplitOptions};
use score2ebook_core::recent::ViewStore;
use score2ebook_core::render::Image;
use score2ebook_core::review::{page_severity, severity};
use score2ebook_core::scan;
use score2ebook_core::selection::PageSelection;
use score2ebook_core::textflow::{prune_flow, reabsorb_for, resolve_flow, FlowItem};
use serde_json::json;

#[cfg(not(target_arch = "wasm32"))]
use std::io::Write;
#[cfg(not(target_arch = "wasm32"))]
use std::net::{SocketAddr, TcpListener};

use crate::changes::{self, ChangeLog};
use crate::presets_json;
use crate::response::Response;
use crate::progress::{Detection, State};

/// HTTP page image width quality; the browser scales it down.
/// Elapsed time for the status line. The browser has no monotonic clock in
/// `std`, so it reads the JavaScript one.
struct Timer {
    #[cfg(not(target_arch = "wasm32"))]
    started: Instant,
    #[cfg(target_arch = "wasm32")]
    started: f64,
}

impl Timer {
    fn start() -> Self {
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            started: Instant::now(),
            #[cfg(target_arch = "wasm32")]
            started: js_sys::Date::now(),
        }
    }

    fn elapsed_ms(&self) -> u64 {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.started.elapsed().as_millis() as u64
        }
        #[cfg(target_arch = "wasm32")]
        {
            (js_sys::Date::now() - self.started) as u64
        }
    }
}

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

fn journal_now_ms() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        score2ebook_core::sessions::now_ms()
    }
    #[cfg(target_arch = "wasm32")]
    {
        js_sys::Date::now() as u64
    }
}

fn owner_process_alive(pid: u32) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        score2ebook_core::sessions::process_alive(pid)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = pid;
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AgentStatus {
    Idle,
    Working,
    Error,
}

impl AgentStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::Error => "error",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "idle" => Some(Self::Idle),
            "working" => Some(Self::Working),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct AgentPresence {
    page: Option<u32>,
    status: AgentStatus,
    owner_pid: Option<u32>,
}

pub struct Editor {
    pdf: PdfDoc,
    doc: Document,
    settings: Settings,
    series: Option<SeriesInfo>,
    translation: Option<TranslationInfo>,
    project_path: Option<PathBuf>,
    out_path: Option<PathBuf>,
    settings_path: Option<PathBuf>,
    bundle_path: Option<PathBuf>,
    source_pdf: Option<PathBuf>,
    ui: UiSettings,
    /// The page the session opens on, from the recent state.
    session_page: Option<u32>,
    /// Where view changes are written; absent in the browser, which uses its
    /// IndexedDB draft through `persistence`.
    view_store: Option<ViewStore>,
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
    /// Undo/redo per page. Session state: never written to the project.
    histories: HashMap<u32, PageHistory>,
    /// Where the project is saved. `None` keeps the desktop file behaviour.
    persistence: Option<Box<dyn Persistence>>,
    /// The source PDF, kept in memory by the browser client so re-detection and
    /// bundles need no filesystem.
    source_bytes: Vec<u8>,
    /// Ephemeral user page; the agent also carries a connection status.
    presence: HashMap<String, u32>,
    agent: Option<AgentPresence>,
    /// Realtime notifications produced by successful mutations; drained by the server loop.
    events: Vec<serde_json::Value>,
    /// Ordered journal of successful mutations for agents and other clients.
    changes: ChangeLog,
}

/// Where a project and its preferences are stored. The desktop app writes
/// files; the browser client keeps them in IndexedDB.
pub trait Persistence: Send + Sync {
    fn save_project(&self, project: &Project) -> Result<()>;
    fn save_settings(&self, settings: &Settings);
}

struct Download {
    bytes: Vec<u8>,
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
        #[cfg(not(target_arch = "wasm32"))]
        let settings_path = score2ebook_core::project::settings_path();
        #[cfg(target_arch = "wasm32")]
        let settings_path: Option<PathBuf> = None;
        #[cfg(not(target_arch = "wasm32"))]
        let saved = settings_path
            .as_deref()
            .map_or_else(Settings::default, score2ebook_core::project::load_settings);
        #[cfg(target_arch = "wasm32")]
        let saved = Settings::default();
        Self {
            pdf,
            doc,
            settings,
            series: None,
            translation: None,
            project_path,
            out_path,
            settings_path,
            bundle_path: None,
            source_pdf: None,
            ui: UiSettings::default(),
            session_page: None,
            view_store: None,
            saved,
            selection: None,
            revisions: HashMap::new(),
            crops: HashMap::new(),
            page_images: HashMap::new(),
            downloads: HashMap::new(),
            download_dir: None,
            detection: None,
            pending: HashSet::new(),
            histories: HashMap::new(),
            persistence: None,
            source_bytes: Vec::new(),
            presence: HashMap::new(),
            agent: None,
            events: Vec::new(),
            changes: ChangeLog::default(),
        }
    }

    /// Keeps the source PDF in memory. The browser client uses this; the
    /// desktop app reads the file instead.
    pub fn with_source_bytes(mut self, bytes: Vec<u8>) -> Self {
        self.source_bytes = bytes;
        self
    }

    /// The current project, detached from the session.
    pub fn project(&self) -> Result<Project> {
        Ok(Project {
            version: PROJECT_VERSION,
            doc: self.doc.clone(),
            settings: self.settings.clone(),
            ui: self.project_ui(),
            series: self.series.clone(),
            translation: self.translation.clone(),
        })
    }

    /// Saves the project through `store` instead of next to the source file.
    pub fn with_persistence(mut self, store: Box<dyn Persistence>) -> Self {
        self.persistence = Some(store);
        self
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

    pub fn with_series(mut self, series: Option<SeriesInfo>) -> Self {
        self.series = series;
        self
    }

    pub fn with_translation(mut self, translation: Option<TranslationInfo>) -> Self {
        self.translation = translation;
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

    /// The page the session opens on, from the recent state.
    pub fn with_session_page(mut self, page: Option<u32>) -> Self {
        self.session_page = page;
        self
    }

    /// Where view changes are written. Native sessions use the recent config;
    /// the browser leaves it empty.
    pub fn with_view_store(mut self, store: Option<ViewStore>) -> Self {
        self.view_store = store;
        self
    }

    /// What a saved project carries as its UI. Native projects no longer store
    /// view preferences; the browser draft still does.
    fn project_ui(&self) -> UiSettings {
        #[cfg(target_arch = "wasm32")]
        {
            self.ui.clone()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            UiSettings::default()
        }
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
        let mut changed = false;
        for page in detection.take_pages() {
            changed = true;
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
            // Detection replaces the page: the edits it had are gone with it.
            self.histories.remove(&index);
        }
        if let Some((mut doc, mode)) = detection.take_final() {
            changed = true;
            // The pipeline returns a bare document; the session's title and
            // source still belong to this project.
            doc.meta = self.doc.meta.clone();
            doc.source = self.doc.source.clone();
            self.doc = doc;
            self.settings.detection_mode = mode;
            self.pending.clear();
            self.histories.clear();
            let _ = self.save_project();
        }
        if changed {
            self.events.push(serde_json::json!({ "type": "meta-changed" }));
            self.events.push(serde_json::json!({
                "type": "review-changed",
                "unresolved": self.unresolved(),
            }));
        }
    }

    /// Overrides where "Save Settings" writes the preferences.
    pub fn with_settings_path(mut self, path: PathBuf) -> Self {
        self.saved = score2ebook_core::project::load_settings(&path);
        self.settings_path = Some(path);
        self
    }

    pub fn source(&self) -> &str {
        &self.doc.source
    }

    pub fn respond(&mut self, method: &str, request_path: &str, body: &[u8]) -> Response {
        self.respond_as(method, request_path, body, None)
    }

    pub fn respond_as(
        &mut self,
        method: &str,
        request_path: &str,
        body: &[u8],
        client: Option<&str>,
    ) -> Response {
        let client = client
            .map(str::trim)
            .filter(|client| !client.is_empty())
            .unwrap_or("local");
        let response = self.respond_inner(method, request_path, body, client);
        let path = request_path
            .split(['?', '#'])
            .next()
            .unwrap_or(request_path);
        self.queue_response_events(method, path, response.status);
        if method != "GET" && (200..300).contains(&response.status) {
            if let Some(spec) = changes::summarize_response(method, path, body, &response.body) {
                self.changes.record(journal_now_ms(), client, spec);
            }
        }
        response
    }

    pub fn take_events(&mut self) -> Vec<serde_json::Value> {
        std::mem::take(&mut self.events)
    }

    fn queue_response_events(&mut self, method: &str, path: &str, status: u16) {
        if method == "GET" || !(200..300).contains(&status) {
            return;
        }
        if path == "/api/presence" {
            self.events.push(serde_json::json!({
                "type": "presence-changed",
                "presence": self.presence_json(),
            }));
            return;
        }
        if path == "/api/review/resolve" {
            self.events.push(serde_json::json!({
                "type": "review-changed",
                "unresolved": self.unresolved(),
            }));
            return;
        }
        if let Some(index) = page_index_from_path(path) {
            if path.ends_with("/review") {
                self.events.push(serde_json::json!({
                    "type": "review-changed",
                    "page": index,
                    "unresolved": self.unresolved(),
                }));
            } else {
                self.events.push(serde_json::json!({
                    "type": "page-changed",
                    "page": index,
                    "revision": self.revision(index),
                    "review": false,
                }));
            }
            return;
        }
        if path == "/api/translation" {
            self.events.push(serde_json::json!({ "type": "meta-changed" }));
            self.events.push(serde_json::json!({ "type": "settings-changed" }));
            return;
        }
        if matches!(
            path,
            "/api/settings" | "/api/settings/save" | "/api/ui"
        ) {
            self.events.push(serde_json::json!({ "type": "settings-changed" }));
            return;
        }
        if matches!(
            path,
            "/api/detect" | "/api/save" | "/api/export" | "/api/split" | "/api/merge"
        ) {
            self.events.push(serde_json::json!({ "type": "meta-changed" }));
        }
    }

    fn respond_inner(
        &mut self,
        method: &str,
        request_path: &str,
        body: &[u8],
        client: &str,
    ) -> Response {
        self.drain_detection();
        let path = request_path
            .split(['?', '#'])
            .next()
            .unwrap_or(request_path);
        // A view change never touches the document, so it is safe while the
        // detector is still publishing pages.
        if method != "GET" && self.detecting() && path != "/api/ui" && path != "/api/presence" {
            return Response::text(409, "detection is still running");
        }
        if method == "GET" {
            if request_path == "/api/display" {
                return Response::json(crate::display::list());
            }
            if let Some(query) = request_path.strip_prefix("/api/display?") {
                return Response::json(crate::display::lookup(query));
            }
            if path == "/api/changes" {
                let since = match parse_changes_since(request_path) {
                    Ok(since) => since,
                    Err(()) => return Response::text(400, "invalid since"),
                };
                let query = self.changes.query(since, Some(client));
                return Response::json(
                    serde_json::to_value(query).unwrap_or_else(|_| json!({})),
                );
            }
        }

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
            ("POST", "/api/review/resolve") => self.resolve_review(body),
            ("PUT", "/api/settings") => self.set_settings(body),
            ("PUT", "/api/translation") => self.set_translation(body),
            ("PUT", "/api/ui") => self.set_ui(body),
            ("PUT", "/api/presence") => self.set_presence(body, client),
            ("POST", "/api/settings/save") => self.save_preferences(),
            ("POST", "/api/save") => self.save_now(body),
            ("POST", "/api/detect") => self.detect(),
            ("POST", "/api/export") => self.export(body),
            ("POST", "/api/split") => self.split_project(body),
            ("POST", "/api/merge") => self.merge_projects(body),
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
            ("PUT", PageRoute::Translation(index)) => self.set_page_translation(index, body),
            ("POST", PageRoute::Edit(index)) => self.edit(index, body),
            ("POST", PageRoute::TextBox(index)) => self.recover_text_box(index, body),
            ("POST", PageRoute::Undo(index)) => self.step_history(index, false),
            ("POST", PageRoute::Redo(index)) => self.step_history(index, true),
            ("GET", PageRoute::Crop(index, id)) => self.crop(index, id),
            _ => Response::text(405, "method not allowed"),
        }
    }


    fn set_presence(&mut self, body: &[u8], caller: &str) -> Response {
        let value: serde_json::Value = match serde_json::from_slice(body) {
            Ok(value) => value,
            Err(error) => return Response::text(400, format!("invalid presence: {error}")),
        };
        let Some(client) = value.get("client").and_then(serde_json::Value::as_str) else {
            return Response::text(400, "client must be agent or user");
        };
        match client {
            "user" => {
                let Some(page) = value
                    .get("page")
                    .and_then(serde_json::Value::as_u64)
                    .and_then(|page| u32::try_from(page).ok())
                else {
                    return Response::text(400, "page must be a loaded page index");
                };
                if !self.doc.pages.iter().any(|loaded| loaded.index == page) {
                    return Response::text(400, format!("page {page} is not loaded"));
                }
                self.presence.insert("user".to_owned(), page);
                Response::json(json!({ "presence": self.presence_json() }))
            }
            "agent" => {
                let connected = match value.get("connected") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::Bool(connected)) => Some(*connected),
                    Some(_) => return Response::text(400, "connected must be a boolean"),
                };
                if connected == Some(false) {
                    self.agent = None;
                    return Response::json(json!({ "presence": self.presence_json() }));
                }
                let status = match value.get("status") {
                    None | Some(serde_json::Value::Null) => None,
                    Some(serde_json::Value::String(status)) => match AgentStatus::parse(status) {
                        Some(status) => Some(status),
                        None => {
                            return Response::text(400, "status must be idle, working or error")
                        }
                    },
                    Some(_) => return Response::text(400, "status must be idle, working or error"),
                };
                let page = match value.get("page") {
                    None => None,
                    Some(serde_json::Value::Null) => Some(None),
                    Some(page_value) => {
                        let Some(page) = page_value
                            .as_u64()
                            .and_then(|page| u32::try_from(page).ok())
                        else {
                            return Response::text(400, "page must be a loaded page index");
                        };
                        if !self.doc.pages.iter().any(|loaded| loaded.index == page) {
                            return Response::text(400, format!("page {page} is not loaded"));
                        }
                        Some(Some(page))
                    }
                };
                if connected.is_none() && status.is_none() && page.is_none() {
                    return Response::text(400, "page or status is required");
                }
                let mut next = self.agent.unwrap_or(AgentPresence {
                    page: None,
                    status: AgentStatus::Idle,
                    owner_pid: None,
                });
                if let Some(status) = status {
                    next.status = status;
                }
                if let Some(page) = page {
                    next.page = page;
                }
                if let Some(pid) = caller
                    .strip_prefix("mcp-")
                    .and_then(|pid| pid.parse::<u32>().ok())
                {
                    next.owner_pid = Some(pid);
                }
                self.agent = Some(next);
                Response::json(json!({ "presence": self.presence_json() }))
            }
            _ => Response::text(400, "client must be agent or user"),
        }
    }

    fn presence_json(&self) -> serde_json::Value {
        let agent = self.agent.and_then(|agent| {
            if agent
                .owner_pid
                .is_some_and(|pid| !owner_process_alive(pid))
            {
                return None;
            }
            Some(json!({
                "connected": true,
                "page": agent.page,
                "status": agent.status.as_str(),
            }))
        });
        let user = self
            .presence
            .get("user")
            .map(|page| json!({ "page": page }));
        json!({
            "agent": agent,
            "user": user,
        })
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

        let mut ui = serde_json::to_value(&self.ui).unwrap_or_else(|_| json!({}));
        if let Some(page) = self.session_page {
            ui["current_page"] = json!(page);
        }

        json!({
            "version": env!("S2E_VERSION"),
            "progress": progress,
            "presence": self.presence_json(),
            "read_only": self.detecting(),
            "pages": pages,
            "unresolved": unresolved,
            "presets": presets_json(),
            "settings": self.settings,
            "series": self.series,
            "translation": self.translation,
            "saved_settings": self.saved,
            "ui": ui,
            "bundle": self.bundle_path.as_ref().map(|path| path.display().to_string()),
            "source": self.doc.source.clone(),
            "project": self.project_path.as_ref().map(|path| path.display().to_string()),
            "output": self.out_path.as_ref().map(|path| path.display().to_string()),
            "settings_path": self.settings_path.as_ref().map(|path| path.display().to_string()),
            "editor": true,
        })
    }

    fn page_json(&self, index: u32) -> Response {
        match self.page_value(index) {
            Some(value) => Response::json(value),
            None => Response::text(404, "page not loaded"),
        }
    }

    fn page_value(&self, index: u32) -> Option<serde_json::Value> {
        let page = self.page(index).ok()?;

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

        Some(json!({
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
            "translation": page.translation,
            "text_repair": page.text_repair,
            "revision": self.revision(page.index),
            "history": self.history_counts(page.index),
        }))
    }

    fn history_counts(&self, index: u32) -> serde_json::Value {
        let history = self.histories.get(&index);
        json!({
            "undo": history.map_or(0, PageHistory::undo_len),
            "redo": history.map_or(0, PageHistory::redo_len),
        })
    }

    /// Records the page as it was before a change that just landed, so undo can
    /// put it back. Failing requests never reach this point.
    fn remember(&mut self, index: u32, before: ModelPage) {
        self.histories.entry(index).or_default().record(before);
    }

    /// Undo or redo one page, then answer with the page it now holds.
    fn step_history(&mut self, index: u32, forward: bool) -> Response {
        let mut history = self.histories.remove(&index).unwrap_or_default();
        let changed = {
            let Ok(page) = self.page_mut(index) else {
                self.histories.insert(index, history);
                return Response::text(404, "page not loaded");
            };
            if forward {
                history.redo(page)
            } else {
                history.undo(page)
            }
        };
        self.histories.insert(index, history);
        if !changed {
            let what = if forward { "redo" } else { "undo" };
            return Response::text(409, format!("nothing to {what}"));
        }

        self.bump_revision(index);
        if let Err(error) = self.save_project() {
            return Response::text(500, format!("saving the project: {error:#}"));
        }
        match self.page_value(index) {
            Some(value) => Response::json(value),
            None => Response::text(404, "page not loaded"),
        }
    }

    /// One structural edit (merge, split, reclassify) as a normal project
    /// change: saved immediately, without re-detecting the page.
    fn edit(&mut self, index: u32, body: &[u8]) -> Response {
        let edit: Edit = match serde_json::from_slice(body) {
            Ok(edit) => edit,
            Err(error) => return Response::text(400, format!("invalid edit: {error}")),
        };
        if let Edit::AddTranslation { language, .. } = &edit {
            if let Some(translation) = &self.translation {
                if language != &translation.target_language {
                    return Response::text(
                        400,
                        format!(
                            "translation block language {language} does not match target language {}",
                            translation.target_language
                        ),
                    );
                }
            }
        }
        let book = self.settings.detection_mode == DetectionMode::Book;
        let (focus, before) = {
            let Ok(page) = self.page_mut(index) else {
                return Response::text(404, "page not loaded");
            };
            let before = page.clone();
            match score2ebook_core::edit::apply_for(page, &edit, book) {
                Ok(focus) => (focus, before),
                Err(error) => return Response::text(400, format!("{error:#}")),
            }
        };
        self.remember(index, before);

        self.bump_revision(index);
        if let Err(error) = self.save_project() {
            return Response::text(500, format!("saving the project: {error:#}"));
        }
        let Some(mut value) = self.page_value(index) else {
            return Response::text(404, "page not loaded");
        };
        value["focus"] = serde_json::to_value(focus).unwrap_or(serde_json::Value::Null);
        Response::json(value)
    }

    /// Recovers the text inside a user-drawn box as one page edit: the new
    /// blocks are inserted, absorption applies, the saved flow is left alone
    /// so `resolve_flow` places them without moving anything else, and one
    /// history entry makes the whole request undoable.
    fn recover_text_box(&mut self, index: u32, body: &[u8]) -> Response {
        let value: serde_json::Value = match serde_json::from_slice(body) {
            Ok(value) => value,
            Err(error) => return Response::text(400, format!("invalid text box: {error}")),
        };
        let rect: Rect = match serde_json::from_value(
            value
                .get("rect")
                .cloned()
                .unwrap_or(serde_json::Value::Null),
        ) {
            Ok(rect) => rect,
            Err(error) => return Response::text(400, format!("invalid box: {error}")),
        };

        let before = {
            let Ok(page) = self.page(index) else {
                return Response::text(404, "page not loaded");
            };
            page.clone()
        };
        let mut next = before.clone();
        let book = self.settings.detection_mode == DetectionMode::Book;
        let group = match score2ebook_core::textbox::regroup_for(&self.pdf, &mut next, rect, book) {
            Ok(group) => group,
            Err(error) => return Response::text(400, format!("{error:#}")),
        };
        {
            let Ok(page) = self.page_mut(index) else {
                return Response::text(404, "page not loaded");
            };
            *page = next;
        }

        self.remember(index, before);
        self.bump_revision(index);
        if let Err(error) = self.save_project() {
            return Response::text(500, format!("saving the project: {error:#}"));
        }

        let Some(mut value) = self.page_value(index) else {
            return Response::text(404, "page not loaded");
        };
        value["focus"] = match group.first {
            Some(id) => json!({ "kind": "text", "id": id }),
            None => serde_json::Value::Null,
        };
        value["merged"] = json!(group.merged);
        value["split"] = json!(group.split);
        value["empty"] = json!(group.empty);
        // `absorbed` is the page's block list; the count needs its own key.
        value["absorbed_count"] = json!(group.absorbed);
        Response::json(value)
    }

    /// The queue in reading order. Page order is what keeps the queue honest:
    /// the rows above and below a page are the pages before and after it in the
    /// book, and "next" never jumps backwards. Severity stays on each finding,
    /// and the filter is how the user goes after one kind at a time.
    fn review_list(&self) -> serde_json::Value {
        let mut pages: Vec<&ModelPage> = self
            .doc
            .pages
            .iter()
            .filter(|page| !page.findings.is_empty())
            .collect();
        pages.sort_by_key(|page| page.index);

        serde_json::Value::Array(
            pages
                .into_iter()
                .map(|page| {
                    let mut entry = review_entry(page);
                    entry["history"] = self.history_counts(page.index);
                    entry
                })
                .collect(),
        )
    }

    /// Marks every pending page that has a finding of the requested kind as
    /// resolved; no kind resolves the whole queue. One save, one history entry
    /// per page, so a bulk pass can still be undone page by page.
    fn resolve_review(&mut self, body: &[u8]) -> Response {
        #[derive(serde::Deserialize)]
        struct Request {
            kind: Option<FindingKind>,
        }
        let request: Request = if body.is_empty() {
            Request { kind: None }
        } else {
            match serde_json::from_slice(body) {
                Ok(request) => request,
                Err(error) => {
                    return Response::text(400, format!("invalid review request: {error}"))
                }
            }
        };

        let mut changed: Vec<(u32, ModelPage)> = Vec::new();
        for page in &mut self.doc.pages {
            if page.review == ReviewStatus::Resolved || page.findings.is_empty() {
                continue;
            }
            if let Some(kind) = request.kind {
                if !page.findings.iter().any(|finding| finding.kind == kind) {
                    continue;
                }
            }
            let before = page.clone();
            page.review = ReviewStatus::Resolved;
            changed.push((page.index, before));
        }

        let touched = !changed.is_empty();
        for (index, before) in changed {
            self.remember(index, before);
        }
        if touched {
            if let Err(error) = self.save_project() {
                return Response::text(500, format!("saving the project: {error:#}"));
            }
        }
        Response::json(self.review_list())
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
        // The editor marks a page visited on its own; that is not an edit and
        // must not fill the undo history.
        let record = value
            .get("record")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        let before = page.clone();
        page.review = status;
        if record {
            self.remember(index, before);
        }
        if let Err(error) = self.save_project() {
            return Response::text(500, format!("saving the project: {error:#}"));
        }
        let Ok(page) = self.page(index) else {
            return Response::text(404, "page not loaded");
        };
        let mut entry = review_entry(page);
        entry["history"] = self.history_counts(index);
        Response::json(entry)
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
        let before = page.clone();
        page.flow = Some(refs);
        self.remember(index, before);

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
                        BlockKind::Code => {
                            body.push_str(&format!(
                                "    <pre data-block=\"{block_index}\" data-flow-block=\"{flow_id}\"><code>{text}</code></pre>\n"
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
                    let alt = figure_alt(region, &self.settings.language);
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
             <html xmlns=\"http://www.w3.org/1999/xhtml\" lang=\"{}\">\n\
               <head><title>{}</title><link rel=\"stylesheet\" type=\"text/css\" href=\"/epub/style.css\"/></head>\n\
               <body>\n{body}  </body>\n\
             </html>\n",
            escape(&self.settings.language),
            escape(&self.doc.meta.title)
        );
        Response::ok("application/xhtml+xml; charset=utf-8", xhtml.into_bytes())
    }

    fn set_regions(&mut self, index: u32, body: &[u8]) -> Response {
        let mut incoming: Vec<Region> = match serde_json::from_slice(body) {
            Ok(regions) => regions,
            Err(error) => return Response::text(400, format!("invalid regions: {error}")),
        };

        let book = self.settings.detection_mode == DetectionMode::Book;
        let (saved, before) = {
            let Ok(page) = self.page_mut(index) else {
                return Response::text(404, "page not loaded");
            };
            let before = page.clone();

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
            // gives its text back.
            reabsorb_for(page, book);
            prune_flow(page);

            (page.regions.clone(), before)
        };

        self.remember(index, before);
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

        let (before, page_index, old_headings, new_headings) = {
            let Ok(page) = self.page_mut(index) else {
                return Response::text(404, "page not loaded");
            };
            if texts.len() != page.text.len() {
                return Response::text(
                    400,
                    format!("expected {} texts, got {}", page.text.len(), texts.len()),
                );
            }
            let before = page.clone();
            let old_headings: Vec<String> = page
                .text
                .iter()
                .filter(|block| block.kind == BlockKind::Heading)
                .map(|block| block.text.clone())
                .collect();
            let old_captions: Vec<String> = page
                .text
                .iter()
                .filter(|block| block.kind == BlockKind::Caption)
                .map(|block| block.text.clone())
                .collect();
            for (block, text) in page.text.iter_mut().zip(texts) {
                block.text = text;
            }
            let new_headings: Vec<String> = page
                .text
                .iter()
                .filter(|block| block.kind == BlockKind::Heading)
                .map(|block| block.text.clone())
                .collect();
            let new_captions: Vec<String> = page
                .text
                .iter()
                .filter(|block| block.kind == BlockKind::Caption)
                .map(|block| block.text.clone())
                .collect();
            score2ebook_core::textflow::sync_caption_region(page, &old_captions, &new_captions);
            (before, page.index, old_headings, new_headings)
        };
        score2ebook_core::chapters::sync_heading_marks(
            &mut self.doc,
            page_index,
            &old_headings,
            &new_headings,
        );
        self.remember(index, before);

        self.bump_revision(index);
        if let Err(error) = self.save_project() {
            return Response::text(500, format!("saving the project: {error:#}"));
        }
        self.page_json(index)
    }

    fn split_project(&mut self, body: &[u8]) -> Response {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = body;
            return Response::text(400, "splitting to disk is not available in the browser");
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.split_project_native(body)
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn split_project_native(&mut self, body: &[u8]) -> Response {
        #[derive(serde::Deserialize)]
        struct Request {
            out_dir: String,
            pages_per_slice: u32,
            #[serde(default)]
            count: Option<u32>,
            #[serde(default)]
            start_page: Option<u32>,
            #[serde(default)]
            previous: Option<String>,
        }
        let request: Request = match serde_json::from_slice(body) {
            Ok(request) => request,
            Err(error) => return Response::text(400, format!("invalid split request: {error}")),
        };
        if request.pages_per_slice == 0 {
            return Response::text(400, "pages_per_slice must be at least 1");
        }
        if request.count == Some(0) {
            return Response::text(400, "count must be at least 1");
        }
        let out_dir = PathBuf::from(&request.out_dir);
        if out_dir.exists() && !out_dir.is_dir() {
            return Response::text(400, "out_dir is not a directory");
        }
        if !out_dir.exists() {
            if let Err(error) = std::fs::create_dir_all(&out_dir) {
                return Response::text(
                    500,
                    format!("creating {}: {error:#}", out_dir.display()),
                );
            }
        }
        if request.previous.is_some() && request.start_page.is_some() {
            return Response::text(400, "start_page cannot be combined with previous");
        }
        let previous = match &request.previous {
            Some(path) => {
                let path = PathBuf::from(path);
                match score2ebook_core::bundle::read_bundle(&path) {
                    Ok(pair) => Some(pair),
                    Err(error) => return Response::text(400, format!("{error:#}")),
                }
            }
            None => None,
        };
        let pdf = match self.source_pdf_bytes() {
            Ok(bytes) => bytes,
            Err(error) => {
                return Response::text(500, format!("reading the source PDF: {error:#}"))
            }
        };
        let project = match self.project() {
            Ok(project) => project,
            Err(error) => {
                return Response::text(500, format!("reading the project: {error:#}"))
            }
        };
        let options = SplitOptions {
            pages_per_slice: request.pages_per_slice,
            count: request.count,
            start_page: request.start_page,
            previous,
        };
        let parent_bundle = self
            .bundle_path
            .as_deref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .map(str::to_owned)
            .or_else(|| {
                Path::new(&project.doc.source)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "source.pdf".to_owned());
        let previous_name = request.previous.as_deref().and_then(|path| {
            Path::new(path)
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned)
        });
        let total_pages = self.pdf.page_count().ok().map(|count| count as u32);
        let slices = match score2ebook_core::series::split_project_with_names(
            &pdf,
            &project,
            &options,
            Some(&parent_bundle),
            previous_name.as_deref(),
            total_pages,
            journal_now_ms(),
        ) {
            Ok(slices) => slices,
            Err(error) => return Response::text(400, format!("{error:#}")),
        };
        if slices.is_empty() {
            return Response::text(400, "document has no pages to split");
        }
        let mut entries = Vec::with_capacity(slices.len());
        for slice in &slices {
            let file = score2ebook_core::series::slice_file_name(&parent_bundle, slice.series.index);
            let path = out_dir.join(file);
            if let Err(error) =
                score2ebook_core::bundle::write_bundle(&path, &pdf, &slice.project)
            {
                return Response::text(
                    500,
                    format!("writing {}: {error:#}", path.display()),
                );
            }
            entries.push(json!({
                "path": path.display().to_string(),
                "index": slice.series.index,
                "total": slice.series.total,
                "first_page": slice.series.first_page,
                "last_page": slice.series.last_page,
                "overlap_next": slice.series.overlap_next,
                "trailing_section": slice.series.trailing_section,
            }));
        }
        let series_id = slices
            .first()
            .map(|slice| slice.series.id.clone())
            .unwrap_or_default();
        Response::json(json!({
            "series_id": series_id,
            "slices": entries,
            "warnings": [],
        }))
    }

    fn merge_projects(&mut self, body: &[u8]) -> Response {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = body;
            return Response::text(400, "merging to a path is not available in the browser");
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.merge_projects_native(body)
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn merge_projects_native(&mut self, body: &[u8]) -> Response {
        #[derive(serde::Deserialize)]
        struct Request {
            inputs: Vec<String>,
            out: String,
            #[serde(default)]
            force: bool,
            #[serde(default)]
            on_conflict: Option<MergeConflict>,
        }
        let request: Request = match serde_json::from_slice(body) {
            Ok(request) => request,
            Err(error) => return Response::text(400, format!("invalid merge request: {error}")),
        };
        let out = PathBuf::from(&request.out);
        let valid_extension = out
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("s2e"));
        if !valid_extension {
            return Response::text(400, "out must end in .s2e");
        }
        if request.inputs.is_empty() {
            return Response::text(400, "at least one slice is required");
        }
        let mut inputs = Vec::with_capacity(request.inputs.len());
        let mut series_id = String::new();
        for name in &request.inputs {
            let path = Path::new(name);
            let bytes = match std::fs::read(path) {
                Ok(bytes) => bytes,
                Err(error) => {
                    return Response::text(
                        500,
                        format!("reading {}: {error}", path.display()),
                    )
                }
            };
            let (pdf, project) = match score2ebook_core::bundle::read_bundle_bytes(&bytes) {
                Ok(pair) => pair,
                Err(error) => return Response::text(400, format!("{error:#}")),
            };
            if series_id.is_empty() {
                if let Some(series) = &project.series {
                    series_id = series.id.clone();
                }
            }
            inputs.push((pdf, project));
        }
        let options = MergeOptions {
            force: request.force,
            on_conflict: request.on_conflict.unwrap_or_default(),
        };
        let outcome = match score2ebook_core::series::merge_slices(
            inputs,
            &request.inputs,
            &options,
            journal_now_ms(),
        ) {
            Ok(outcome) => outcome,
            Err(error) => return Response::text(400, format!("{error:#}")),
        };
        if let Err(error) =
            score2ebook_core::bundle::write_bundle(&out, &outcome.pdf, &outcome.project)
        {
            return Response::text(500, format!("writing {}: {error:#}", out.display()));
        }
        Response::json(json!({
            "path": out.display().to_string(),
            "pages": outcome.project.doc.pages.len(),
            "series_id": series_id,
            "warnings": outcome.warnings,
        }))
    }

    fn set_translation(&mut self, body: &[u8]) -> Response {
        #[derive(serde::Deserialize)]
        struct Request {
            source_language: String,
            target_language: String,
            #[serde(default)]
            source_bundle: Option<String>,
            #[serde(default)]
            status: Option<TranslationStatus>,
        }
        let request: Request = match serde_json::from_slice(body) {
            Ok(request) => request,
            Err(error) => return Response::text(400, format!("invalid translation: {error}")),
        };
        if self.series.is_none() {
            return Response::text(
                400,
                "translation requires a slice bundle with series metadata; run s2e split first",
            );
        }
        if !is_language_tag(&request.source_language) {
            return Response::text(
                400,
                "source_language must be a BCP-47 tag such as es or pt-BR",
            );
        }
        if !is_language_tag(&request.target_language) {
            return Response::text(
                400,
                "target_language must be a BCP-47 tag such as es or pt-BR",
            );
        }
        if request.source_language == request.target_language {
            return Response::text(400, "source_language and target_language must differ");
        }
        let status = request.status.unwrap_or_else(|| {
            self.translation
                .as_ref()
                .map_or(TranslationStatus::InProgress, |translation| {
                    translation.status
                })
        });
        let source_bundle = request.source_bundle.or_else(|| {
            self.translation
                .as_ref()
                .and_then(|translation| translation.source_bundle.clone())
        });
        let now = journal_now_ms();
        self.translation = Some(TranslationInfo {
            source_language: request.source_language,
            target_language: request.target_language.clone(),
            source_bundle,
            status,
            updated_at: now,
        });
        self.settings.language = request.target_language.clone();
        if let Some(series) = &mut self.series {
            series.language = request.target_language;
            series.updated_at = now;
        }
        let pages: Vec<u32> = self.doc.pages.iter().map(|page| page.index).collect();
        for index in pages {
            self.bump_revision(index);
        }
        if let Err(error) = self.save_project() {
            return Response::text(500, format!("saving the project: {error:#}"));
        }
        Response::json(json!({
            "translation": self.translation,
            "settings": self.settings,
            "series": self.series,
        }))
    }

    fn set_page_translation(&mut self, index: u32, body: &[u8]) -> Response {
        #[derive(serde::Deserialize)]
        struct Request {
            status: PageTranslationStatus,
            #[serde(default)]
            blocks: Option<Vec<u32>>,
        }
        let request: Request = match serde_json::from_slice(body) {
            Ok(request) => request,
            Err(error) => {
                return Response::text(400, format!("invalid page translation: {error}"))
            }
        };
        let Some(translation) = self.translation.as_ref() else {
            return Response::text(
                400,
                "translation metadata is missing; set it with PUT /api/translation first",
            );
        };
        let language = translation.target_language.clone();
        let Ok(page) = self.page_mut(index) else {
            return Response::text(404, "page not loaded");
        };
        let blocks = request.blocks.unwrap_or_default();
        if let Err(error) = score2ebook_core::edit::validate_translation_blocks(page, &blocks) {
            return Response::text(400, format!("{error:#}"));
        }
        let before = page.clone();
        for id in blocks {
            if let Some(block) = page.text.iter_mut().find(|block| block.id == id) {
                let added = block
                    .translation
                    .as_ref()
                    .is_some_and(|translation| translation.added);
                let source_block = block
                    .translation
                    .as_ref()
                    .and_then(|translation| translation.source_block);
                block.translation = Some(TextTranslation {
                    language: language.clone(),
                    added,
                    source_block,
                });
            }
        }
        page.translation = Some(PageTranslation {
            status: request.status,
            updated_at: journal_now_ms(),
        });
        self.remember(index, before);
        self.bump_revision(index);
        if let Err(error) = self.save_project() {
            return Response::text(500, format!("saving the project: {error:#}"));
        }
        self.page_json(index)
    }

    fn set_ui(&mut self, body: &[u8]) -> Response {
        let value: serde_json::Value = match serde_json::from_slice(body) {
            Ok(value) => value,
            Err(error) => return Response::text(400, format!("invalid ui settings: {error}")),
        };
        let ui: UiSettings = match serde_json::from_value(value.clone()) {
            Ok(ui) => ui,
            Err(error) => return Response::text(400, format!("invalid ui settings: {error}")),
        };
        let page = value
            .get("current_page")
            .and_then(serde_json::Value::as_u64)
            .map(|page| page as u32);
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
        if !matches!(ui.mode.as_deref(), None | Some("edit") | Some("preview")) {
            return Response::text(400, "mode must be edit or preview");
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
        if let Some(page) = page {
            self.session_page = Some(page);
        }
        if let Some(store) = &self.view_store {
            if let Err(error) = store.save(&self.ui, self.session_page) {
                return Response::text(500, format!("saving the view state: {error:#}"));
            }
        }
        // The browser keeps the UI in its IndexedDB draft; the native project
        // never receives a view change.
        if let Some(store) = &self.persistence {
            match self.project() {
                Ok(project) => {
                    if let Err(error) = store.save_project(&project) {
                        return Response::text(500, format!("saving the project: {error:#}"));
                    }
                }
                Err(error) => {
                    return Response::text(500, format!("saving the project: {error:#}"))
                }
            }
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
        if !is_language_tag(&settings.language) {
            return Response::text(400, "language must be a BCP-47 tag such as es or pt-BR");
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

        let language_changed = self.settings.language != settings.language;
        self.settings = settings;
        if language_changed {
            let now = journal_now_ms();
            if let Some(series) = &mut self.series {
                series.language = self.settings.language.clone();
                series.updated_at = now;
            }
            if let Some(translation) = &mut self.translation {
                translation.target_language = self.settings.language.clone();
                translation.updated_at = now;
            }
        }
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
        let mut doc =
            match score2ebook_core::pipeline::skeleton_document(&self.pdf, self.selection.as_ref())
            {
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
        self.histories.clear();
        self.pending = self.doc.pages.iter().map(|page| page.index).collect();
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.detection = Some(Detection::start(
                path,
                options,
                self.selection.clone(),
                total,
            ));
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (path, total);
            if self.source_bytes.is_empty() {
                return Response::text(
                    400,
                    "re-detection needs the source PDF, which this session did not keep",
                );
            }
            match PdfDoc::open_bytes(&self.source_bytes, "session.pdf") {
                Ok(pdf) => {
                    self.detection = Some(Detection::run_inline(
                        pdf,
                        options,
                        self.selection.clone(),
                    ));
                }
                Err(error) => {
                    return Response::text(500, format!("opening the source: {error:#}"));
                }
            }
        }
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
            let started = Timer::start();
            if let Err(error) = self.save_project().and_then(|()| self.write_bundle()) {
                return Response::text(500, format!("saving the project: {error:#}"));
            }
            let rendered = self.render_bytes(extension == "cbz");
            let bytes = match rendered {
                Ok(bytes) => bytes,
                Err(error) => return Response::text(500, format!("export failed: {error:#}")),
            };
            let name = format!("{}.{}", self.download_stem(), extension);
            let mime = if extension == "cbz" {
                "application/vnd.comicbook+zip"
            } else {
                "application/epub+zip"
            };
            self.downloads.insert(
                "output".to_owned(),
                Download {
                    bytes: bytes.clone(),
                    mime,
                    name: name.clone(),
                },
            );
            return Response::json(json!({
                "output": name.clone(),
                "download": "/download/output",
                "name": name,
                "elapsed_ms": started.elapsed_ms(),
                "unresolved": self.unresolved(),
            }));
        }

        #[cfg(target_arch = "wasm32")]
        return Response::text(400, "choose the download option instead of a path");
        #[cfg(not(target_arch = "wasm32"))]
        self.export_to_path(body)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn export_to_path(&mut self, body: &[u8]) -> Response {
#[cfg(not(target_arch = "wasm32"))]
match path_from_body(body, "output") {
    Ok(Some(path)) => self.out_path = Some(path),
    Ok(None) => {}
    Err(error) => return Response::text(400, error),
}
#[cfg(not(target_arch = "wasm32"))]
let Some(out_path) = self.out_path.clone() else {
    return Response::text(400, "choose an output path");
};
let started = Timer::start();
if let Err(error) = self.save_project().and_then(|()| self.write_bundle()) {
    return Response::text(500, format!("saving the project: {error:#}"));
}
#[cfg(not(target_arch = "wasm32"))]
match self.render_to(&out_path) {
    Ok(()) => {
        if let Err(error) = self.save_project() {
            return Response::text(500, format!("saving the project: {error:#}"));
        }
        Response::json(json!({
            "output": out_path.display().to_string(),
            "elapsed_ms": started.elapsed_ms(),
            "unresolved": self.unresolved(),
        }))
    }
    Err(error) => Response::text(500, format!("export failed: {error:#}")),
}
    }

    fn render_bytes(&self, is_cbz: bool) -> Result<Vec<u8>> {
        let options = self.settings.to_options();
        let crops = render_all(&self.pdf, &self.doc, &options)?;

        if is_cbz {
            let images = cbz_pages(&self.doc, &crops)?;
            score2ebook_core::cbz::cbz_bytes(&images)
        } else {
            let mut book = build_epub(&self.doc, &crops, &self.settings.language)?;
            book.style = style_sheet(&self.settings.text);
            score2ebook_core::epub::epub_bytes(&book)
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn render_to(&self, out_path: &Path) -> Result<()> {
        let is_cbz = out_path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("cbz"));
        let bytes = self.render_bytes(is_cbz)?;
        std::fs::write(out_path, bytes)?;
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
        Response::attachment(download.mime, download.name.clone(), download.bytes.clone())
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

    #[cfg(not(target_arch = "wasm32"))]
    pub fn serve(mut self, addr: SocketAddr) -> Result<()> {
        let listener = TcpListener::bind(addr)?;
        println!("edit: http://{}/", listener.local_addr()?);
        std::io::stdout().flush()?;
        crate::http::serve(listener, |method, path, body| {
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
        #[cfg(target_arch = "wasm32")]
        if bundle.is_some() {
            return Response::text(400, "saving to a path is not available in the browser");
        }
        #[cfg(not(target_arch = "wasm32"))]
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
            let (bytes, name) = match self.save_download() {
                Ok(download) => download,
                Err(error) => return Response::text(500, format!("saving the project: {error:#}")),
            };
            self.downloads.insert(
                "project".to_owned(),
                Download {
                    bytes,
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
    fn save_download(&self) -> Result<(Vec<u8>, String)> {
        let bytes = self.bundle_bytes()?;
        let name = format!("{}.S2E", self.download_stem());
        Ok((bytes, name))
    }

    /// The `.S2E` container for the current project, in memory.
    fn bundle_bytes(&self) -> Result<Vec<u8>> {
        let pdf = self.source_pdf_bytes()?;
        let project = Project {
            version: PROJECT_VERSION,
            doc: self.doc.clone(),
            settings: self.settings.clone(),
            ui: self.project_ui(),
            series: self.series.clone(),
            translation: self.translation.clone(),
        };
        if let Some(store) = &self.persistence {
            store.save_project(&project)?;
        }
        score2ebook_core::bundle::write_bundle_bytes(&pdf, &project)
    }

    fn write_bundle(&self) -> Result<()> {
        #[cfg(target_arch = "wasm32")]
        {
            Ok(())
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            match &self.bundle_path {
                Some(bundle) => self.write_bundle_to(bundle),
                None => Ok(()),
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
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
            ui: self.project_ui(),
            series: self.series.clone(),
            translation: self.translation.clone(),
        };
        score2ebook_core::bundle::write_bundle(bundle, &pdf, &project)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn source_path(&self) -> Option<PathBuf> {
        self.source_pdf.clone().or_else(|| {
            let path = Path::new(&self.doc.source);
            path.is_file().then(|| path.to_path_buf())
        })
    }

    /// The source PDF bytes: the copy the session keeps in memory when it has
    /// one (the browser), otherwise the file on disk (the desktop app).
    fn source_pdf_bytes(&self) -> Result<Vec<u8>> {
        if !self.source_bytes.is_empty() {
            return Ok(self.source_bytes.clone());
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let source = self
                .source_path()
                .ok_or_else(|| anyhow::anyhow!("the session has no source PDF"))?;
            std::fs::read(&source).map_err(|error| anyhow::anyhow!("reading the source: {error}"))
        }
        #[cfg(target_arch = "wasm32")]
        {
            Err(anyhow::anyhow!("the session has no source PDF"))
        }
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
        let project = Project {
            version: PROJECT_VERSION,
            doc: self.doc.clone(),
            settings: self.settings.clone(),
            ui: self.project_ui(),
            series: self.series.clone(),
            translation: self.translation.clone(),
        };
        if let Some(store) = &self.persistence {
            return store.save_project(&project);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(path) = &self.project_path else {
                return Ok(());
            };
            return project.save(path);
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = project;
            Ok(())
        }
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
    let findings: Vec<serde_json::Value> = page
        .findings
        .iter()
        .map(|finding| {
            json!({
                "kind": finding.kind,
                "detail": finding.detail,
                "severity": severity(finding.kind),
            })
        })
        .collect();
    json!({
        "page": page.index,
        "status": page.review,
        "severity": page_severity(page),
        "findings": findings,
    })
}

enum PageRoute {
    Page(u32),
    Preview(u32),
    Regions(u32),
    Text(u32),
    Review(u32),
    Flow(u32),
    Translation(u32),
    Edit(u32),
    TextBox(u32),
    Undo(u32),
    Redo(u32),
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
            | Self::Translation(index)
            | Self::Edit(index)
            | Self::TextBox(index)
            | Self::Undo(index)
            | Self::Redo(index)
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
            Some("translation") => Some(Self::Translation(index)),
            Some("edit") => Some(Self::Edit(index)),
            Some("text-box") => Some(Self::TextBox(index)),
            Some("undo") => Some(Self::Undo(index)),
            Some("redo") => Some(Self::Redo(index)),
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

fn parse_changes_since(request_path: &str) -> Result<Option<u64>, ()> {
    let Some((_, query)) = request_path.split_once('?') else {
        return Ok(None);
    };
    for pair in query.split('&') {
        if let Some(value) = pair.strip_prefix("since=") {
            return value.parse::<u64>().map(Some).map_err(|_| ());
        }
    }
    Ok(None)
}

/// BCP-47 in the shape the EPUB schema accepts: a two or three letter lowercase
/// primary subtag, then dotless alphanumeric subtags, e.g. `es`, `en`, `pt-BR`.
fn page_index_from_path(path: &str) -> Option<u32> {
    let rest = path.strip_prefix("/api/page/")?;
    rest.split('/').next()?.parse().ok()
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
