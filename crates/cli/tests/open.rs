use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn fixture_bundle() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    let fixture = score2ebook_testkit::build_fixture(score2ebook_testkit::FixtureKind::WithChords);
    let pdf = dir.path().join("book.pdf");
    std::fs::copy(fixture.path(), &pdf).unwrap();
    let bundle = dir.path().join("book.S2E");
    let status = Command::new(env!("CARGO_BIN_EXE_s2e"))
        .args(["bundle", pdf.to_str().unwrap(), "--out", bundle.to_str().unwrap()])
        .env("SCORE2EBOOK_CONFIG_DIR", &config)
        .status()
        .unwrap();
    assert!(status.success());
    (dir, bundle, config)
}

struct SessionChild {
    child: Child,
    stdout: BufReader<std::process::ChildStdout>,
}

impl SessionChild {
    fn start(args: &[&str], config: &Path) -> (Self, String) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_s2e"))
            .args(args)
            .args(["--port", "0"])
            .env("SCORE2EBOOK_CONFIG_DIR", config)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let mut session = Self { child, stdout };
        let mut line = String::new();
        session.stdout.read_line(&mut line).unwrap();
        (session, line.trim().to_owned())
    }

    fn kill(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for SessionChild {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn port_of_url(url: &str) -> u16 {
    url.split("127.0.0.1:")
        .nth(1)
        .and_then(|rest| rest.split(['/', '?']).next())
        .and_then(|port| port.parse().ok())
        .expect("url has a port")
}

fn run_open(config: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_s2e"))
        .arg("open")
        .args(args)
        .env("SCORE2EBOOK_CONFIG_DIR", config)
        .output()
        .unwrap()
}

fn open_print_when_ready(config: &Path) -> Option<String> {
    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        let output = run_open(config, &["--print"]);
        if output.status.success() {
            return Some(String::from_utf8_lossy(&output.stdout).trim().to_owned());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

fn list_until(config: &Path, check: impl Fn(&str) -> bool) -> String {
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut last = String::new();
    while Instant::now() < deadline {
        let output = run_open(config, &["--list"]);
        last = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if check(&last) {
            return last;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    last
}

#[test]
fn edit_session_is_listed_printed_and_pruned_after_kill() {
    let (_dir, bundle, config) = fixture_bundle();
    let (session, line) = SessionChild::start(
        &["edit", bundle.to_str().unwrap()],
        &config,
    );
    assert!(line.starts_with("edit: http://127.0.0.1:"), "{line:?}");
    let recent = std::fs::read_to_string(config.join("recent.json"))
        .expect("a successful edit records the source");
    assert!(recent.contains("book.S2E"), "{recent}");
    let port = port_of_url(line.trim_start_matches("edit: "));

    let printed = open_print_when_ready(&config).expect("open --print");
    assert!(printed.ends_with("/edit"), "{printed}");
    assert!(printed.contains(&format!("127.0.0.1:{port}/")), "{printed}");

    let list = list_until(&config, |text| text.contains("edit") && text.contains(&port.to_string()));
    assert!(list.contains("edit"), "{list:?}");
    assert!(list.contains(&port.to_string()), "{list:?}");

    session.kill();
    let empty = list_until(&config, |text| text.is_empty());
    assert!(empty.is_empty(), "stale session was not pruned: {empty:?}");
    let output = run_open(&config, &["--print"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("no live s2e sessions"), "{stderr}");
}

#[test]
fn preview_and_launcher_also_register() {
    let (_dir, bundle, config) = fixture_bundle();
    let (preview, line) = SessionChild::start(
        &["preview", bundle.to_str().unwrap()],
        &config,
    );
    assert!(line.starts_with("preview: http://127.0.0.1:"), "{line:?}");
    let list = list_until(&config, |text| text.contains("preview"));
    assert!(list.contains("preview"), "{list:?}");

    let (_launcher, launch_line) = SessionChild::start(&["edit"], &config);
    assert!(launch_line.starts_with("edit: http://127.0.0.1:"), "{launch_line:?}");
    assert!(launch_line.ends_with("/start"), "{launch_line:?}");
    let list = list_until(&config, |text| text.contains("launcher") && text.contains("/start"));
    assert!(list.contains("launcher"), "{list:?}");
    assert!(list.contains("/start"), "{list:?}");
    drop(preview);
}

#[test]
fn open_picks_the_newest_live_session_and_filters_by_port() {
    let (_dir, bundle, config) = fixture_bundle();
    let (first, first_line) = SessionChild::start(
        &["edit", bundle.to_str().unwrap()],
        &config,
    );
    let first_port = port_of_url(first_line.trim_start_matches("edit: "));
    assert!(open_print_when_ready(&config).is_some());
    std::thread::sleep(Duration::from_millis(30));
    let (_second, second_line) = SessionChild::start(
        &["edit", bundle.to_str().unwrap()],
        &config,
    );
    let second_port = port_of_url(second_line.trim_start_matches("edit: "));
    assert_ne!(first_port, second_port);

    let newest = open_print_when_ready(&config).expect("newest session");
    assert!(newest.contains(&format!("127.0.0.1:{second_port}/")), "{newest}");

    let output = run_open(&config, &["--port", &first_port.to_string(), "--print"]);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let selected = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    assert!(selected.contains(&format!("127.0.0.1:{first_port}/")), "{selected}");
    drop(first);
}

#[test]
fn open_with_no_sessions_fails() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    let output = run_open(&config, &["--print"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("no live s2e sessions"), "{stderr}");
}

#[test]
fn open_list_rejects_print_and_port() {
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    let output = run_open(&config, &["--list", "--print"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--list"));
    let output = run_open(&config, &["--list", "--port", "1234"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--list"));
}
