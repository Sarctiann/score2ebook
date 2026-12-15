use score2ebook_core::epub::{style_sheet, Chapter, ChapterItem, EpubBook};
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, Options};
use score2ebook_core::project::TextStyle;
use score2ebook_core::selection::PageSelection;
use score2ebook_testkit::build_pages;
use score2ebook_ui::Preview;

fn preview() -> (tempfile::NamedTempFile, Preview) {
    let fixture = build_pages(2);
    let pdf = PdfDoc::open(fixture.path()).unwrap();
    let selection = PageSelection::parse("1").unwrap();
    let doc = detect_pages(&pdf, &Options::default(), Some(&selection)).unwrap();
    let book = EpubBook {
        title: "Book".to_owned(),
        author: None,
        language: "es".to_owned(),
        chapters: vec![Chapter {
            title: "One".to_owned(),
            items: vec![ChapterItem::Paragraph {
                text: "hola".to_owned(),
                page: 0,
            }],
        }],
        style: style_sheet(&TextStyle::default()),
    };
    (fixture, Preview::new(pdf, doc, book, 110.0))
}

#[test]
fn the_shell_and_stylesheet_are_served() {
    let (_fixture, mut preview) = preview();
    let shell = preview.respond("/");
    assert_eq!(shell.status, 200);
    assert!(shell.content_type.starts_with("text/html"));
    assert!(String::from_utf8_lossy(&shell.body).contains("<title>s2e</title>"));

    let css = preview.respond("/epub/style.css");
    assert_eq!(css.status, 200);
    assert!(String::from_utf8_lossy(&css.body).contains("font-family"));
}

#[test]
fn icon_buttons_are_square() {
    let (_fixture, mut preview) = preview();
    let css = String::from_utf8_lossy(&preview.respond("/assets/app.css").body).into_owned();
    let rule = css
        .split(".icon-button {")
        .nth(1)
        .expect("the icon button rule")
        .split('}')
        .next()
        .unwrap();
    // A square button is what lets the whole toolbar fit on one line.
    assert!(rule.contains("width: var(--control-height)"));
    assert!(rule.contains("height: var(--control-height)"));
    assert!(rule.contains("padding: 0"));

    // The size presets are text buttons and are square too.
    let sizes = css
        .split("#sizes button {")
        .nth(1)
        .expect("the size preset rule")
        .split('}')
        .next()
        .unwrap();
    assert!(sizes.contains("width: var(--control-height)"));
}

#[test]
fn chapters_and_images_are_served_with_their_source_bytes() {
    let (_fixture, mut preview) = preview();
    let chapter = preview.respond("/epub/ch/1.xhtml");
    assert_eq!(chapter.status, 200);
    assert!(String::from_utf8_lossy(&chapter.body).contains("hola"));

    assert_eq!(preview.respond("/epub/ch/99.xhtml").status, 404);
    assert_eq!(preview.respond("/epub/img/nope.png").status, 404);
}

#[test]
fn the_display_endpoint_reports_the_screen() {
    let (_fixture, mut preview) = preview();
    let query = preview.respond("/api/display?w=1352&h=878&dpr=2");
    assert_eq!(query.status, 200);
    let value: serde_json::Value = serde_json::from_slice(&query.body).unwrap();
    assert!(value.get("display").is_some());

    let list = preview.respond("/api/display");
    assert_eq!(list.status, 200);
    let value: serde_json::Value = serde_json::from_slice(&list.body).unwrap();
    assert!(value["displays"].is_array());
}

#[test]
fn unselected_pages_are_not_rendered() {
    let (_fixture, mut preview) = preview();
    assert_eq!(preview.respond("/pdf/1.png").status, 404);
    let png = preview.respond("/pdf/0.png");
    assert_eq!(png.status, 200);
    assert_eq!(&png.body[..8], b"\x89PNG\r\n\x1a\n");
}

#[test]
fn meta_route_is_json() {
    let (_fixture, mut preview) = preview();
    let response = preview.respond("/api/meta");
    assert_eq!(response.status, 200);
    assert!(response.content_type.starts_with("application/json"));
    let value: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    assert_eq!(value["pages"].as_array().unwrap().len(), 1);
    assert_eq!(value["editor"], false);
}

#[test]
fn a_preview_can_carry_the_project_ui_options() {
    use score2ebook_core::project::UiSettings;

    let (_fixture, preview) = preview();
    let mut preview = preview.with_ui(UiSettings {
        preset: Some("7".to_owned()),
        reading_theme: Some("dark".to_owned()),
        ..Default::default()
    });
    let meta: serde_json::Value =
        serde_json::from_slice(&preview.respond("/api/meta").body).unwrap();
    assert_eq!(meta["ui"]["preset"], "7");
    assert_eq!(meta["ui"]["reading_theme"], "dark");
}

#[test]
fn the_preview_meta_reports_the_build_version() {
    let (_fixture, mut preview) = preview();
    let meta: serde_json::Value =
        serde_json::from_slice(&preview.respond("/api/meta").body).unwrap();
    let version = meta["version"].as_str().expect("meta has a version");
    assert!(version.starts_with('v'), "{version}");
}

#[test]
fn the_footer_is_hidden_while_the_sidebar_is_collapsed() {
    let (_fixture, mut preview) = preview();
    let css = String::from_utf8_lossy(&preview.respond("/assets/app.css").body).into_owned();
    assert!(css.contains("#sidebar:not(.open) #credits"), "collapsed rule");
}

#[test]
fn the_shell_carries_the_credits_footer() {
    let (_fixture, mut preview) = preview();
    let shell = String::from_utf8_lossy(&preview.respond("/").body).into_owned();
    let start = shell.find("<footer id=\"credits\"").expect("footer");
    let end = shell[start..].find("</footer>").expect("footer end");
    let footer = &shell[start..start + end];
    assert!(footer.contains("credits-version"));
    assert!(footer.contains("https://github.com/Sarctiann"));
    assert!(footer.contains("id=\"credits-tooltip\""));
    assert!(footer.contains("AGPL-3.0"));
    assert!(footer.contains("Apache-2.0"));
    assert!(footer.contains("BSD-2-Clause"));
    assert!(footer.contains("THIRD-PARTY.md"));
}

#[test]
fn the_third_party_file_lists_the_bundled_components() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../THIRD-PARTY.md");
    let text = std::fs::read_to_string(path).expect("THIRD-PARTY.md exists");
    for needle in [
        "MuPDF",
        "AGPL-3.0",
        "Tesseract",
        "Apache-2.0",
        "tessdata",
        "Leptonica",
        "BSD-2-Clause",
        "Tauri",
    ] {
        assert!(text.contains(needle), "missing {needle}");
    }
    assert!(text.contains("Cargo.lock"));
}

#[test]
fn the_shell_carries_the_detection_progress() {
    let (_fixture, mut preview) = preview();
    let shell = String::from_utf8_lossy(&preview.respond("/").body).into_owned();
    assert!(shell.contains("id=\"detect-progress\""));
    assert!(shell.contains("id=\"detect-progress-text\""));

    let js = String::from_utf8_lossy(&preview.respond("/assets/app.js").body).into_owned();
    assert!(js.contains("progress.state"));
    assert!(js.contains("detect-progress"));
}

#[test]
fn the_shell_carries_a_confirm_dialog() {
    let (_fixture, mut preview) = preview();
    let shell = String::from_utf8_lossy(&preview.respond("/").body).into_owned();
    assert!(shell.contains("id=\"confirm\""));
    assert!(shell.contains("id=\"confirm-message\""));

    let js = String::from_utf8_lossy(&preview.respond("/assets/app.js").body).into_owned();
    assert!(js.contains("function appConfirm"));
}

#[test]
fn the_save_button_saves_and_offers_save_as() {
    let (_fixture, mut preview) = preview();
    let shell = String::from_utf8_lossy(&preview.respond("/").body).into_owned();
    assert!(shell.contains("Shift-click or Ctrl+Shift+S"));

    let js = String::from_utf8_lossy(&preview.respond("/assets/app.js").body).into_owned();
    // A plain save writes back to the known bundle; only a save-as, or the
    // first save of a session with no file, asks for a path.
    assert!(js.contains("async function saveProject(saveAs = false)"));
    assert!(js.contains("if (!saveAs && known)"));
    assert!(js.contains("saveProject(event.shiftKey)"));
}

#[test]
fn the_shell_has_agent_presence_and_session_polling() {
    let (_fixture, mut preview) = preview();
    let shell = String::from_utf8_lossy(&preview.respond("/").body).into_owned();
    assert!(shell.contains("id=\"presence-chip\""));
    assert!(shell.contains("id=\"presence-text\""));

    let js = String::from_utf8_lossy(&preview.respond("/assets/app.js").body).into_owned();
    assert!(js.contains("/api/presence"));
    assert!(js.contains("function pollSession"));
    assert!(js.contains("presence.agent"));
}

#[test]
fn the_shell_uses_websocket_events_with_safe_resync_and_reconnect() {
    let (_fixture, mut preview) = preview();
    let js = String::from_utf8_lossy(&preview.respond("/assets/app.js").body).into_owned();
    assert!(js.contains("/ws"));
    assert!(js.contains("new WebSocket"));
    assert!(js.contains("page-changed"));
    assert!(js.contains("review-changed"));
    assert!(js.contains("presence-changed"));
    assert!(js.contains("settings-changed"));
    assert!(js.contains("scheduleRealtimeReconnect"));
    assert!(js.contains("isLocalDraftActive"));
}

#[test]
fn the_shell_guards_unsaved_settings_and_inflight_mutations_from_remote_meta_refresh() {
    let (_fixture, mut preview) = preview();
    let js = String::from_utf8_lossy(&preview.respond("/assets/app.js").body).into_owned();
    assert!(js.contains("isSettingsFieldActive"));
    assert!(js.contains("pendingSettingsRefresh = true"));
}

#[test]
fn the_inspector_offers_copyable_connect_command_and_mcp_docs_link() {
    let (_fixture, mut preview) = preview();
    let html = String::from_utf8_lossy(&preview.respond("/").body).into_owned();
    let js = String::from_utf8_lossy(&preview.respond("/assets/app.js").body).into_owned();
    assert!(html.contains("id=\"agent-connect-command\""));
    assert!(html.contains("id=\"agent-connect-copy\""));
    assert!(html.contains("id=\"agent-connect-copied\""));
    assert!(html.contains("id=\"agent-connect-target\""));
    assert!(html.contains("id=\"agent-connect-docs\""));
    assert!(html.contains("https://github.com/Sarctiann/score2ebook/blob/main/docs/mcp.md"));
    assert!(html.contains("Set up agent access (MCP)"));
    assert!(js.contains("/s2e:connect"));
    assert!(js.contains("updateAgentConnection"));
    assert!(js.contains("navigator.clipboard"));
    assert!(js.contains("agent-connect-command"));
}

#[test]
fn the_browser_api_helper_identifies_as_user() {
    let (_fixture, mut preview) = preview();
    let js = String::from_utf8_lossy(&preview.respond("/assets/app.js").body).into_owned();
    assert!(js.contains("\"X-S2E-Client\": \"user\""));
}

#[test]
fn edit_mode_toggle_uses_view_state_not_server_read_only() {
    let (_fixture, mut preview) = preview();
    let js = String::from_utf8_lossy(&preview.respond("/assets/app.js").body).into_owned();
    assert!(js.contains("state.editMode && !state.meta?.read_only"));
    assert!(!js.contains("state.meta.read_only = !edit;"));
}

#[test]
fn the_agent_badge_shows_connection_status_and_same_page() {
    let (_fixture, mut preview) = preview();
    let js = String::from_utf8_lossy(&preview.respond("/assets/app.js").body).into_owned();
    let css = String::from_utf8_lossy(&preview.respond("/assets/app.css").body).into_owned();
    assert!(js.contains("Agent · connected"));
    assert!(js.contains(" · same page"));
    assert!(js.contains("chip.dataset.status"));
    assert!(css.contains(".presence-chip[data-status=\"working\"]"));
    assert!(css.contains(".presence-chip[data-status=\"error\"]"));
    assert!(css.contains(".presence-chip.same-page"));
}
