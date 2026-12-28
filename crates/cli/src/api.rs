//! Headless access to the editor session: one-shot requests, JSON-lines for
//! agents, and a small human REPL. All document operations go through the same
//! `Editor::respond` router as the browser.

use std::io::{self, BufRead, IsTerminal, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use base64::Engine;
use clap::{Args, ValueEnum};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use score2ebook_core::project::DetectionMode;
use score2ebook_core::sessions::{SessionEntry, SessionKind};
use score2ebook_ui::editor::Editor;
use score2ebook_ui::http::{Client, Server, ShutdownHandle};
use score2ebook_ui::response::Response;
use score2ebook_ui::session::{Session, SessionRequest, SettingsOverrides};

use crate::ColorArg;

const PROTOCOL: u32 = 1;

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum ApiMode {
    Jsonl,
    Repl,
}

#[derive(Clone, Copy, Debug, ValueEnum)]
pub enum ApiModeArg {
    Jsonl,
    Repl,
    Auto,
    Music,
    Book,
}

#[derive(Clone, Debug, Args)]
pub struct ApiOptions {
    /// Source PDF, or a .S2E project bundle that already carries the decisions.
    #[arg(long)]
    pub source: PathBuf,
    /// Existing .S2E project to reuse with a PDF source.
    #[arg(long)]
    pub project: Option<PathBuf>,
    /// Detect only these physical pages, e.g. 1-10 or 12,40,45-48.
    #[arg(long)]
    pub pages: Option<String>,
    /// Default output path for export requests.
    #[arg(long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub dpi: Option<f32>,
    #[arg(long)]
    pub target_width: Option<u32>,
    #[arg(long)]
    pub screen_height: Option<u32>,
    #[arg(long, value_enum)]
    pub color_mode: Option<ColorArg>,
    /// Detection mode (`auto`/`music`/`book`) for PDF input, or the legacy
    /// transport spelling (`jsonl`/`repl`). Use --transport with a detection mode.
    #[arg(long, value_enum)]
    pub mode: Option<ApiModeArg>,
    /// Interaction transport: jsonl (default) or repl.
    #[arg(long, value_enum)]
    pub transport: Option<ApiMode>,
    /// One-shot HTTP-style method.
    #[arg(long)]
    pub method: Option<String>,
    /// One-shot editor route.
    #[arg(long)]
    pub path: Option<String>,
    /// One-shot JSON request body.
    #[arg(long)]
    pub body: Option<String>,
    /// Open the shared editor in the default browser when the session starts.
    #[arg(long)]
    pub open: bool,
    /// Fixed port for the interactive editor server; defaults to an ephemeral port.
    #[arg(long)]
    pub port: Option<u16>,
}

#[derive(Debug, Deserialize)]
struct ApiRequest {
    protocol: u32,
    id: String,
    method: String,
    path: String,
    body: Option<Value>,
}

#[derive(Debug, Serialize)]
struct ApiError {
    code: String,
    message: String,
}

#[derive(Debug, Serialize)]
struct ApiResponse {
    protocol: u32,
    id: Option<String>,
    ok: bool,
    status: u16,
    content_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    filename: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    encoding: Option<String>,
    body: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<ApiError>,
}

pub fn run(options: ApiOptions) -> Result<ExitCode> {
    let one_shot_body = match &options.body {
        Some(body) => {
            Some(serde_json::from_str::<Value>(body).context("invalid JSON body for --body")?)
        }
        None => None,
    };
    if options.method.is_some() != options.path.is_some() {
        bail!("--method and --path must be supplied together");
    }
    if options.body.is_some() && options.method.is_none() {
        bail!("--body requires --method and --path");
    }
    let one_shot = options.method.is_some();
    if one_shot && (options.open || options.port.is_some()) {
        bail!("--open and --port are only valid for interactive sessions");
    }
    let (transport, detection_mode) = resolve_modes(&options)?;

    let mut session = Session::open(SessionRequest {
        source: options.source.clone(),
        pages: options.pages.clone(),
        project: options.project.clone(),
        output: options.output.clone(),
        overrides: SettingsOverrides {
            dpi: options.dpi,
            target_width_px: options.target_width,
            screen_px_height: options.screen_height,
            color_mode: options.color_mode.map(Into::into),
            detection_mode,
        },
    })?;

    if one_shot {
        wait_for_detection(session.editor_mut())?;
        let request = ApiRequest {
            protocol: PROTOCOL,
            id: "request".to_owned(),
            method: options.method.expect("checked above"),
            path: options.path.expect("checked above"),
            body: one_shot_body,
        };
        let response = execute(session.editor_mut(), request)?;
        write_json_line(&response)?;
        return Ok(if response.ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        });
    }

    run_interactive(session, &options, transport)
}

fn resolve_modes(options: &ApiOptions) -> Result<(ApiMode, Option<DetectionMode>)> {
    let mut transport = options.transport;
    let mut detection = None;
    match options.mode {
        Some(ApiModeArg::Jsonl) => {
            if transport.is_some_and(|value| !matches!(value, ApiMode::Jsonl)) {
                bail!("--mode and --transport disagree");
            }
            transport = Some(ApiMode::Jsonl);
        }
        Some(ApiModeArg::Repl) => {
            if transport.is_some_and(|value| !matches!(value, ApiMode::Repl)) {
                bail!("--mode and --transport disagree");
            }
            transport = Some(ApiMode::Repl);
        }
        Some(ApiModeArg::Auto) => detection = Some(DetectionMode::Auto),
        Some(ApiModeArg::Music) => detection = Some(DetectionMode::Music),
        Some(ApiModeArg::Book) => detection = Some(DetectionMode::Book),
        None => {}
    }
    Ok((transport.unwrap_or(ApiMode::Jsonl), detection))
}

struct ShutdownOnDrop(ShutdownHandle);

impl Drop for ShutdownOnDrop {
    fn drop(&mut self) {
        self.0.shutdown();
    }
}

fn run_interactive(session: Session, options: &ApiOptions, mode: ApiMode) -> Result<ExitCode> {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], options.port.unwrap_or(0)));
    let listener = TcpListener::bind(addr)?;
    let port = listener.local_addr()?.port();
    let server = Server::start(listener)?;
    let client = server.client();
    let shutdown = server.shutdown_handle();
    let url = format!("http://127.0.0.1:{port}/edit");

    let registration = score2ebook_core::sessions::register(SessionEntry {
        pid: std::process::id(),
        port,
        url: url.clone(),
        kind: SessionKind::Api,
        source: Some(options.source.display().to_string()),
        started_at: score2ebook_core::sessions::now_ms(),
    });
    let _registration = match registration {
        Ok(guard) => Some(guard),
        Err(error) => {
            eprintln!("s2e: could not register the session: {error:#}");
            None
        }
    };
    eprintln!("editor: {url}");

    if options.open {
        if let Err(error) = crate::open::browser(&url) {
            eprintln!("s2e: could not open the browser for {url}: {error:#}");
        }
    }

    let agent_client = client.clone();
    let agent_shutdown = shutdown.clone();
    let agent = std::thread::spawn(move || -> Result<ExitCode> {
        let _guard = ShutdownOnDrop(agent_shutdown);
        wait_for_detection_client(&agent_client)?;
        match mode {
            ApiMode::Jsonl => run_jsonl(&agent_client)?,
            ApiMode::Repl => run_repl(&agent_client)?,
        }
        Ok(ExitCode::SUCCESS)
    });

    session.run_server(server)?;
    let agent_result = agent
        .join()
        .map_err(|_| anyhow::anyhow!("the api thread panicked"))?;
    agent_result
}

fn wait_for_detection(editor: &mut Editor) -> Result<()> {
    let mut last = None;
    loop {
        let response = editor.respond("GET", "/api/meta", &[]);
        if wait_progress(&response.body, &mut last)? {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn wait_for_detection_client(client: &Client) -> Result<()> {
    let mut last = None;
    loop {
        let response = client.request("GET", "/api/meta", &[])?;
        if wait_progress(&response.body, &mut last)? {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn wait_progress(body: &[u8], last: &mut Option<u64>) -> Result<bool> {
    let meta: Value =
        serde_json::from_slice(body).context("reading session metadata while waiting for detection")?;
    let progress = &meta["progress"];
    if progress.is_null() {
        return Ok(true);
    }
    let state = progress["state"].as_str().unwrap_or_default();
    let done = progress["done"].as_u64().unwrap_or_default();
    let total = progress["total"].as_u64().unwrap_or_default();
    if *last != Some(done) {
        eprintln!("detecting {done}/{total}");
        *last = Some(done);
    }
    match state {
        "ready" => Ok(true),
        "failed" => {
            let message = progress["error"].as_str().unwrap_or("unknown error");
            bail!("detection failed: {message}");
        }
        _ => Ok(false),
    }
}

fn parse_request(line: &str) -> std::result::Result<ApiRequest, String> {
    let request: ApiRequest = serde_json::from_str(line).map_err(|error| error.to_string())?;
    if request.protocol != PROTOCOL {
        return Err(format!(
            "unsupported protocol {}; expected {PROTOCOL}",
            request.protocol
        ));
    }
    if request.method.is_empty() || request.path.is_empty() {
        return Err("method and path must not be empty".to_owned());
    }
    Ok(request)
}

fn request_body(body: Option<Value>) -> Result<Vec<u8>> {
    body.map(|body| serde_json::to_vec(&body).map_err(anyhow::Error::from))
        .transpose()
        .map(Option::unwrap_or_default)
}

fn execute(editor: &mut Editor, request: ApiRequest) -> Result<ApiResponse> {
    let body = request_body(request.body)?;
    let response = editor.respond_as(&request.method, &request.path, &body, Some("api"));
    Ok(encode_response(Some(request.id), response))
}

fn execute_client(client: &Client, request: ApiRequest) -> Result<ApiResponse> {
    let body = request_body(request.body)?;
    let response = client.request(&request.method, &request.path, &body)?;
    Ok(encode_response(Some(request.id), response))
}

fn encode_response(id: Option<String>, response: Response) -> ApiResponse {
    let ok = (200..300).contains(&response.status);
    let (encoding, body) = encode_body(&response);
    let error = (!ok).then(|| {
        let message = body.as_str().map_or_else(
            || serde_json::to_string(&body).unwrap_or_else(|_| response.status.to_string()),
            str::to_owned,
        );
        ApiError {
            code: "http_error".to_owned(),
            message,
        }
    });
    ApiResponse {
        protocol: PROTOCOL,
        id,
        ok,
        status: response.status,
        content_type: response.content_type.to_owned(),
        filename: response.filename,
        encoding,
        body,
        error,
    }
}

fn encode_body(response: &Response) -> (Option<String>, Value) {
    if response.body.is_empty() {
        return (None, Value::Null);
    }
    if response.content_type.starts_with("application/json") {
        if let Ok(value) = serde_json::from_slice::<Value>(&response.body) {
            return (None, value);
        }
    }
    if response.content_type.starts_with("text/") {
        return (
            None,
            Value::String(String::from_utf8_lossy(&response.body).into_owned()),
        );
    }
    (
        Some("base64".to_owned()),
        Value::String(base64::engine::general_purpose::STANDARD.encode(&response.body)),
    )
}

fn protocol_error(id: Option<String>, message: impl Into<String>) -> ApiResponse {
    ApiResponse {
        protocol: PROTOCOL,
        id,
        ok: false,
        status: 400,
        content_type: "application/json".to_owned(),
        filename: None,
        encoding: None,
        body: Value::Null,
        error: Some(ApiError {
            code: "invalid_request".to_owned(),
            message: message.into(),
        }),
    }
}

fn write_json_line(response: &ApiResponse) -> Result<()> {
    let stdout = io::stdout();
    let mut stdout = stdout.lock();
    writeln!(stdout, "{}", serde_json::to_string(response)?)?;
    stdout.flush()?;
    Ok(())
}

fn run_jsonl(client: &Client) -> Result<()> {
    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let id = serde_json::from_str::<Value>(&line)
            .ok()
            .and_then(|value| value.get("id").and_then(Value::as_str).map(str::to_owned));
        let response = match parse_request(&line) {
            Ok(request) => execute_client(client, request)?,
            Err(error) => protocol_error(id, error),
        };
        write_json_line(&response)?;
    }
    Ok(())
}

fn run_repl(client: &Client) -> Result<()> {
    let stdin = io::stdin();
    let interactive = stdin.is_terminal();
    let mut stdout = io::stdout();
    loop {
        if interactive {
            write!(stdout, "s2e> ")?;
            stdout.flush()?;
        }
        let mut line = String::new();
        if stdin.read_line(&mut line)? == 0 {
            break;
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let args = match shell_words::split(line) {
            Ok(args) => args,
            Err(error) => {
                writeln!(stdout, "error: {error}")?;
                continue;
            }
        };
        let Some(command) = args.first().map(String::as_str) else {
            continue;
        };
        if matches!(command, "quit" | "exit") {
            break;
        }
        if command == "help" {
            print_repl_help(&mut stdout)?;
            continue;
        }
        if command == "settings" && args.len() == 1 {
            let response = execute_client(
                client,
                ApiRequest {
                    protocol: PROTOCOL,
                    id: "settings".to_owned(),
                    method: "GET".to_owned(),
                    path: "/api/meta".to_owned(),
                    body: None,
                },
            )?;
            if response.ok {
                writeln!(
                    stdout,
                    "{}",
                    serde_json::to_string_pretty(&response.body["settings"])?
                )?;
            } else {
                print_repl_response(&mut stdout, &response)?;
            }
            continue;
        }

        let request = match repl_request(&args) {
            Ok(request) => request,
            Err(error) => {
                writeln!(stdout, "error: {error}")?;
                continue;
            }
        };
        let response = execute_client(client, request)?;
        print_repl_response(&mut stdout, &response)?;
    }
    Ok(())
}

fn repl_request(args: &[String]) -> std::result::Result<ApiRequest, String> {
    let command = args.first().map(String::as_str).unwrap_or_default();
    let (method, path, body): (String, String, Option<Value>) = match command {
        "meta" => ("GET".to_owned(), "/api/meta".to_owned(), None),
        "review" => ("GET".to_owned(), "/api/review".to_owned(), None),
        "page" => {
            let index = required_arg(args, 1, "page <index>")?;
            ("GET".to_owned(), format!("/api/page/{index}"), None)
        }
        "get" => {
            let path = required_arg(args, 1, "get <path>")?;
            ("GET".to_owned(), path.to_owned(), None)
        }
        "request" => {
            let method = required_arg(args, 1, "request <METHOD> <PATH> [JSON]")?;
            let path = required_arg(args, 2, "request <METHOD> <PATH> [JSON]")?;
            let body = optional_json(args, 3)?;
            (method.to_owned(), path.to_owned(), body)
        }
        "edit" | "regions" | "text" | "flow" | "textbox" => {
            let index = required_arg(args, 1, &format!("{command} <page> <JSON>"))?;
            let body = required_arg(args, 2, &format!("{command} <page> <JSON>"))?;
            let body = parse_json(&body)?;
            let (method, suffix) = match command {
                "edit" => ("POST".to_owned(), "edit"),
                "regions" => ("PUT".to_owned(), "regions"),
                "text" => ("PUT".to_owned(), "text"),
                "flow" => ("PUT".to_owned(), "flow"),
                "textbox" => ("POST".to_owned(), "text-box"),
                _ => unreachable!(),
            };
            (
                method.to_owned(),
                format!("/api/page/{index}/{suffix}"),
                Some(body),
            )
        }
        "undo" | "redo" => {
            let index = required_arg(args, 1, &format!("{command} <page>"))?;
            (
                "POST".to_owned(),
                format!("/api/page/{index}/{command}"),
                None,
            )
        }
        "resolve" => (
            "POST".to_owned(),
            "/api/review/resolve".to_owned(),
            optional_json(args, 1)?,
        ),
        "settings" => {
            let body = required_arg(args, 1, "settings <JSON>")?;
            (
                "PUT".to_owned(),
                "/api/settings".to_owned(),
                Some(parse_json(&body)?),
            )
        }
        "save" => {
            let body = match args.get(1) {
                Some(path) => json!({ "bundle": path }),
                None => json!({}),
            };
            ("POST".to_owned(), "/api/save".to_owned(), Some(body))
        }
        "export" => {
            let output = required_arg(args, 1, "export <output>")?;
            (
                "POST".to_owned(),
                "/api/export".to_owned(),
                Some(json!({ "output": output })),
            )
        }
        "detect" => ("POST".to_owned(), "/api/detect".to_owned(), None),
        "presence" => {
            let page = required_arg(args, 1, "presence <page>")?;
            let page: u32 = page
                .parse()
                .map_err(|_| "page must be a non-negative integer".to_owned())?;
            (
                "PUT".to_owned(),
                "/api/presence".to_owned(),
                Some(json!({ "client": "agent", "page": page })),
            )
        }
        _ => return Err(format!("unknown command: {command}; try help")),
    };

    Ok(ApiRequest {
        protocol: PROTOCOL,
        id: command.to_owned(),
        method: method.to_ascii_uppercase(),
        path,
        body,
    })
}

fn required_arg(args: &[String], index: usize, usage: &str) -> std::result::Result<String, String> {
    args.get(index)
        .cloned()
        .ok_or_else(|| format!("usage: {usage}"))
}

fn optional_json(args: &[String], index: usize) -> std::result::Result<Option<Value>, String> {
    args.get(index)
        .map_or(Ok(None), |value| parse_json(value).map(Some))
}

fn parse_json(text: &str) -> std::result::Result<Value, String> {
    serde_json::from_str(text).map_err(|error| format!("invalid JSON: {error}"))
}

fn print_repl_response(stdout: &mut impl Write, response: &ApiResponse) -> Result<()> {
    if response.encoding.as_deref() == Some("base64") {
        let mut value = serde_json::to_value(response)?;
        let encoded = response.body.as_str().unwrap_or_default();
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_or(0, |bytes| bytes.len());
        value["body"] = json!({ "encoding": "base64", "bytes": bytes });
        writeln!(stdout, "{}", serde_json::to_string_pretty(&value)?)?;
    } else {
        writeln!(stdout, "{}", serde_json::to_string_pretty(response)?)?;
    }
    Ok(())
}

fn print_repl_help(stdout: &mut impl Write) -> Result<()> {
    writeln!(
        stdout,
        "commands:\n  meta | review | page <index> | get <path>\n  request <METHOD> <PATH> [JSON]\n  edit|regions|text|flow|textbox <page> <JSON>\n  undo <page> | redo <page> | resolve [JSON]\n  settings [JSON] | save [bundle] | export <output> | detect\n  presence <page>\n  help | quit"
    )?;
    Ok(())
}
