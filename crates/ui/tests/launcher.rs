use std::io::{Read, Write};
use std::net::TcpStream;

use std::sync::Once;

use score2ebook_ui::launcher::Launcher;

/// Keeps the recent list away from the real user configuration.
/// Tests that open paths write the shared recent file; run them one at a time.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
        .lock()
        .unwrap()
}

fn isolated_config() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_path_buf();
        std::mem::forget(dir);
        std::env::set_var("SCORE2EBOOK_CONFIG_DIR", path);
    });
}

#[test]
fn the_start_page_lists_recent_documents() {
    let mut launcher = Launcher::new(true);
    let page = launcher.respond("GET", "/start", &[]);
    assert_eq!(page.status, 200);
    let html = String::from_utf8_lossy(&page.body);
    assert!(html.contains("recent-list"));
    assert!(html.contains("recent-field"));
    let js = launcher.respond("GET", "/assets/start.js", &[]);
    assert!(String::from_utf8_lossy(&js.body).contains("/api/recent"));
}

#[test]
fn the_start_page_primary_action_wears_the_accent_blue() {
    let mut launcher = Launcher::new(true);
    let css = launcher.respond("GET", "/assets/start.css", &[]);
    assert_eq!(css.status, 200);
    let css = String::from_utf8_lossy(&css.body).into_owned();

    let rule = css
        .split("button.primary {")
        .nth(1)
        .expect("the primary button rule")
        .split('}')
        .next()
        .unwrap();
    assert!(rule.contains("var(--active-bg)"));
    assert!(rule.contains("var(--active-ink)"));
    assert!(rule.contains("var(--active-border)"));
    // Both themes define the trio: the light fill and the lifted dark border.
    assert!(css.contains("--active-bg: #37699c"));
    assert!(css.contains("--active-bg: #2f5b8a"));
    assert!(css.contains("--active-border: #7aa7d8"));
}

fn css_rule<'a>(css: &'a str, selector: &str) -> &'a str {
    css.split(&format!("{selector} {{"))
        .nth(1)
        .unwrap_or_else(|| panic!("missing {selector} rule"))
        .split('}')
        .next()
        .unwrap()
}

#[test]
fn the_start_card_stays_inside_the_viewport_and_scrolls() {
    let mut launcher = Launcher::new(true);
    let css = launcher.respond("GET", "/assets/start.css", &[]);
    let css = String::from_utf8_lossy(&css.body);
    let rule = css_rule(&css, "main");

    assert!(rule.contains("max-height: calc(100vh - 78px)"), "{rule}");
    assert!(rule.contains("overflow-y: auto"), "{rule}");
}

#[test]
fn the_start_card_is_centered_between_equal_viewport_gaps() {
    let mut launcher = Launcher::new(true);
    let css = launcher.respond("GET", "/assets/start.css", &[]);
    let css = String::from_utf8_lossy(&css.body);

    let body = css_rule(&css, "body");
    assert!(body.contains("display: grid"), "{body}");
    assert!(body.contains("place-items: center"), "{body}");

    let titlebar = css_rule(&css, ".titlebar");
    assert!(titlebar.contains("position: fixed"), "{titlebar}");

    let main = css_rule(&css, "main");
    assert!(main.contains("margin: 0 auto"), "{main}");
}

#[test]
fn only_the_recent_items_scroll_under_a_fixed_heading() {
    let mut launcher = Launcher::new(true);
    let page = launcher.respond("GET", "/start", &[]);
    let html = String::from_utf8_lossy(&page.body);
    let heading = html.find(">Recent</span>").expect("the Recent heading");
    let list = html
        .find("<ul id=\"recent-list\"")
        .expect("the recent list");
    assert!(heading < list, "the Recent heading must precede the list");

    let css = launcher.respond("GET", "/assets/start.css", &[]);
    let css = String::from_utf8_lossy(&css.body);
    let rule = css_rule(&css, ".recent");
    assert!(rule.contains("max-height: 40vh"), "{rule}");
    assert!(rule.contains("min-height: 0"), "{rule}");
    assert!(rule.contains("overflow-y: auto"), "{rule}");
    assert!(rule.contains("overscroll-behavior: contain"), "{rule}");
}

fn fixture_bytes() -> Vec<u8> {
    let fixture = score2ebook_testkit::build_fixture(score2ebook_testkit::FixtureKind::WithChords);
    std::fs::read(fixture.path()).unwrap()
}

fn get(port: u16, path: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let status = response.split_whitespace().nth(1).unwrap().parse().unwrap();
    let body = response
        .split_once("\r\n\r\n")
        .map_or(String::new(), |(_, body)| body.to_owned());
    (status, body)
}

#[test]
fn upload_starts_a_session_server() {
    let mut launcher = Launcher::new(false);
    let response = launcher.respond("POST", "/api/open?name=book.pdf&pages=", &fixture_bytes());
    assert_eq!(response.status, 200);
    let value: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    let url = value["url"].as_str().unwrap();
    assert!(url.ends_with("/edit"));
    let port: u16 = url
        .strip_prefix("http://127.0.0.1:")
        .unwrap()
        .split('/')
        .next()
        .unwrap()
        .parse()
        .unwrap();

    let (status, body) = get(port, "/api/meta");
    assert_eq!(status, 200);
    let meta: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert!(meta["project"].is_null());
    assert!(meta["output"].is_null());
    assert!(meta["source"].as_str().unwrap().ends_with("book.pdf"));
    assert_eq!(meta["pages"].as_array().unwrap().len(), 1);
}

#[test]
fn a_native_path_starts_a_session_server() {
    let _serial = serial();
    isolated_config();
    let dir = tempfile::tempdir().unwrap();
    let pdf = dir.path().join("book.pdf");
    std::fs::write(&pdf, fixture_bytes()).unwrap();
    let mut launcher = Launcher::new(true);
    let request = format!("/api/open-path?path={}&pages=", pdf.to_str().unwrap());
    let response = launcher.respond("POST", &request, &[]);
    assert_eq!(response.status, 200);
    let value: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
    let url = value["url"].as_str().unwrap();
    assert!(url.ends_with("/edit?shell=tauri"));
    let port: u16 = url
        .strip_prefix("http://127.0.0.1:")
        .unwrap()
        .split('/')
        .next()
        .unwrap()
        .parse()
        .unwrap();

    let (status, body) = get(port, "/api/meta");
    assert_eq!(status, 200);
    let meta: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert!(meta["source"].as_str().unwrap().ends_with("book.pdf"));
    assert!(meta["project"].is_null());
}

#[test]
fn upload_rejects_an_unknown_extension() {
    let mut launcher = Launcher::new(false);
    let response = launcher.respond("POST", "/api/open?name=book.txt", &fixture_bytes());
    assert_eq!(response.status, 400);
    assert!(String::from_utf8_lossy(&response.body).contains("PDF"));
}

#[test]
fn upload_rejects_an_empty_body() {
    let mut launcher = Launcher::new(false);
    let response = launcher.respond("POST", "/api/open?name=book.pdf", &[]);
    assert_eq!(response.status, 400);
}

#[test]
fn opening_a_path_records_it_and_removes_it() {
    let _serial = serial();
    isolated_config();
    let dir = tempfile::tempdir().unwrap();
    let pdf = dir.path().join("recent.pdf");
    std::fs::write(&pdf, fixture_bytes()).unwrap();

    let mut launcher = Launcher::new(true);
    let request = format!("/api/open-path?path={}&pages=", pdf.to_str().unwrap());
    assert_eq!(launcher.respond("POST", &request, &[]).status, 200);

    let recent: serde_json::Value =
        serde_json::from_slice(&launcher.respond("GET", "/api/recent", &[]).body).unwrap();
    let stored = recent
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["path"].as_str().unwrap().ends_with("recent.pdf"))
        .expect("the opened path is recent")
        .clone();

    let remove = format!(
        "/api/recent/remove?path={}",
        stored["path"].as_str().unwrap()
    );
    let after: serde_json::Value =
        serde_json::from_slice(&launcher.respond("POST", &remove, &[]).body).unwrap();
    assert!(!after
        .as_array()
        .unwrap()
        .iter()
        .any(|entry| entry["path"] == stored["path"]));
}

#[test]
fn a_failed_native_open_does_not_enter_recent() {
    let _serial = serial();
    isolated_config();
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("broken.pdf");
    std::fs::write(&bad, b"not a pdf").unwrap();
    let mut launcher = Launcher::new(true);
    let request = format!("/api/open-path?path={}&pages=", bad.to_str().unwrap());
    let response = launcher.respond("POST", &request, &[]);
    assert_eq!(response.status, 400);
    let recent: serde_json::Value =
        serde_json::from_slice(&launcher.respond("GET", "/api/recent", &[]).body).unwrap();
    let key = score2ebook_core::recent::canonical_key(&bad);
    assert!(
        !recent
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["path"] == key),
        "failed open polluted recent: {recent}"
    );
}
