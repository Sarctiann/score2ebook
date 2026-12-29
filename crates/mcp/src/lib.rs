//! Shared Model Context Protocol stdio server for score2ebook.

use std::io::{BufRead, Write};

use serde_json::{json, Value};

mod bridge;
mod skills;
mod tools;

use bridge::Bridge;
use skills::SkillCatalog;
use tools::CallOutcome;

pub const PROTOCOL_VERSION: &str = "2026-07-28";
pub const SERVER_NAME: &str = "s2e";

const INSTRUCTIONS: &str = "Use s2e to work on a live score2ebook session. Start with sessions_list or the /s2e:connect <port> command, then call connect with the port shown in the app inspector. Before every connected tool call, s2e checks for changes made by the user or other clients; if any exist, the tool returns a short change notice without executing. Read the notice, re-read the affected state, and retry your tool call. Changes made by this agent are not announced back to it. Inspect get_meta and get_page before editing; page indices are zero-based. Page edits update agent presence automatically. Slices carry series metadata: split_project creates tomos and merge_projects restores a plain project. Translation state lives on the project, pages and text blocks; added blocks next to images use the literal <<traducción>> marker, and code listings and formulas are not translated. Use book mode (settings.detection_mode) for prose and technical books: headings, figures, formula image regions and the text_repair audit. Save and export explicitly. Never run re-detection without user confirmation. Use the s2e skills for conversion, book, slice, merge, translation and quality-review workflows.";

pub(crate) struct RpcError {
    pub code: i32,
    pub message: String,
}

impl RpcError {
    pub(crate) fn method_not_found(method: &str) -> Self {
        Self {
            code: -32601,
            message: format!("method not found: {method}"),
        }
    }

    pub(crate) fn invalid_params(message: impl Into<String>) -> Self {
        Self {
            code: -32602,
            message: message.into(),
        }
    }

    pub(crate) fn internal(message: impl Into<String>) -> Self {
        Self {
            code: -32603,
            message: message.into(),
        }
    }
}

#[derive(Default)]
pub(crate) struct Server {
    bridge: Bridge,
}

impl Server {
    pub(crate) fn handle_request(&mut self, method: &str, params: &Value) -> Result<Value, RpcError> {
        match method {
            "server/discover" => Ok(json!({
                "resultType": "complete",
                "supportedVersions": [PROTOCOL_VERSION],
                "capabilities": capabilities(),
                "_meta": {
                    "io.modelcontextprotocol/serverInfo": server_info()
                },
                "instructions": INSTRUCTIONS,
                "ttlMs": 300_000,
                "cacheScope": "public"
            })),
            "initialize" => {
                let requested = params
                    .get("protocolVersion")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let version = if requested == "2025-11-25" {
                    "2025-11-25"
                } else {
                    "2024-11-05"
                };
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": capabilities(),
                    "serverInfo": server_info(),
                    "instructions": INSTRUCTIONS
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({
                "resultType": "complete",
                "ttlMs": 300_000,
                "cacheScope": "public",
                "tools": tools::tool_definitions()
            })),
            "tools/call" => {
                let name = params
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| RpcError::invalid_params("missing string parameter: name"))?;
                let empty = Value::Object(serde_json::Map::new());
                let arguments = params
                    .get("arguments")
                    .filter(|value| !value.is_null())
                    .unwrap_or(&empty);
                if !arguments.is_object() {
                    return Err(RpcError::invalid_params("tool arguments must be an object"));
                }
                let outcome = tools::call_tool(&mut self.bridge, name, arguments)?;
                Ok(match outcome {
                    CallOutcome::Success(value) => json!({
                        "resultType": "complete",
                        "content": [{ "type": "text", "text": value.to_string() }]
                    }),
                    CallOutcome::Notice(text) => json!({
                        "resultType": "complete",
                        "content": [{ "type": "text", "text": text }]
                    }),
                    CallOutcome::ToolError(message) => json!({
                        "resultType": "complete",
                        "content": [{ "type": "text", "text": message }],
                        "isError": true
                    }),
                })
            }
            "prompts/list" => Ok(json!({
                "resultType": "complete",
                "ttlMs": 300_000,
                "cacheScope": "public",
                "prompts": [tools::connect_prompt()]
            })),
            "prompts/get" => tools::prompt_get(params),
            "skills/list" => {
                let catalog = SkillCatalog::embedded().map_err(rpc_internal)?;
                Ok(skills::list_response(&catalog))
            }
            "skills/get" => {
                let uri = required_uri(params)?;
                let catalog = SkillCatalog::embedded().map_err(rpc_internal)?;
                skills::get_response(&catalog, uri)
            }
            "resources/list" => {
                let catalog = SkillCatalog::embedded().map_err(rpc_internal)?;
                Ok(skills::resources_list_response(&catalog))
            }
            "resources/read" => {
                let uri = required_uri(params)?;
                let catalog = SkillCatalog::embedded().map_err(rpc_internal)?;
                skills::resources_read_response(&catalog, uri)
            }
            other => Err(RpcError::method_not_found(other)),
        }
    }
}

fn required_uri(params: &Value) -> Result<&str, RpcError> {
    params
        .get("uri")
        .and_then(Value::as_str)
        .ok_or_else(|| RpcError::invalid_params("missing string parameter: uri"))
}

fn rpc_internal(error: anyhow::Error) -> RpcError {
    RpcError::internal(format!("{error:#}"))
}

fn capabilities() -> Value {
    json!({
        "tools": {},
        "prompts": {},
        "resources": {},
        "extensions": {
            "io.modelcontextprotocol/skills": {}
        }
    })
}

fn server_info() -> Value {
    json!({
        "name": SERVER_NAME,
        "version": env!("CARGO_PKG_VERSION")
    })
}

/// Runs the newline-delimited JSON-RPC MCP server over arbitrary streams.
pub fn serve<R: BufRead, W: Write>(reader: R, writer: &mut W) -> anyhow::Result<()> {
    let mut server = Server::default();
    for line in reader.lines() {
        let line = line?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let message: Value = match serde_json::from_str(trimmed) {
            Ok(value) => value,
            Err(error) => {
                write_response(
                    writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": null,
                        "error": { "code": -32700, "message": format!("parse error: {error}") }
                    }),
                )?;
                continue;
            }
        };
        let Some(object) = message.as_object() else {
            write_response(
                writer,
                &json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32600, "message": "invalid request" }
                }),
            )?;
            continue;
        };
        let id = object.get("id").cloned();
        let Some(method) = object.get("method").and_then(Value::as_str) else {
            if let Some(id) = id {
                write_response(
                    writer,
                    &json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": -32600, "message": "invalid request: missing method" }
                    }),
                )?;
            }
            continue;
        };
        // Notifications never receive a response.
        let Some(id) = id else {
            continue;
        };
        let params = object.get("params").cloned().unwrap_or(Value::Null);
        let response = match server.handle_request(method, &params) {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(error) => json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": error.code, "message": error.message }
            }),
        };
        write_response(writer, &response)?;
    }
    server.bridge.disconnect();
    Ok(())
}

fn write_response<W: Write>(writer: &mut W, response: &Value) -> anyhow::Result<()> {
    serde_json::to_writer(&mut *writer, response)?;
    writer.write_all(b"\n")?;
    writer.flush()?;
    Ok(())
}

/// Runs the server on process stdin/stdout; stdout carries protocol lines only.
pub fn run_stdio() -> anyhow::Result<()> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    serve(stdin.lock(), &mut out)
}
