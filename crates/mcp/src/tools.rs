//! MCP tool definitions, argument validation and connect prompt.

use serde_json::{json, Value};

use crate::bridge::Bridge;
use crate::RpcError;

pub(crate) enum CallOutcome {
    Success(Value),
    Notice(String),
    ToolError(String),
}

const CONNECTED_TOOLS: &[&str] = &[
    "get_meta",
    "get_review",
    "get_page",
    "update_text",
    "update_regions",
    "update_flow",
    "edit_page",
    "text_box",
    "set_review",
    "resolve_review",
    "set_presence",
    "save",
    "export",
];

fn schema(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false
    })
}

fn page_schema() -> Value {
    json!({"type": "integer", "minimum": 0})
}

fn tool(name: &str, description: &str, input_schema: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema
    })
}

pub(crate) fn tool_definitions() -> Vec<Value> {
    vec![
        tool(
            "sessions_list",
            "List live s2e sessions registered on this machine. Use the port shown in the app inspector with connect when several are open.",
            schema(json!({}), &[]),
        ),
        tool(
            "connect",
            "Attach this MCP process to the live s2e session at the given localhost port. Validates that the port serves the editable session API and reports a summary.",
            schema(
                json!({"port": {"type": "integer", "minimum": 1, "maximum": 65535}}),
                &["port"],
            ),
        ),
        tool(
            "get_meta",
            "Read metadata for the connected live session: pages, review counts, presence, progress, settings paths and source/bundle paths.",
            schema(json!({}), &[]),
        ),
        tool(
            "get_review",
            "Read the review queue (pages with findings, their status and findings) from the connected live session.",
            schema(json!({}), &[]),
        ),
        tool(
            "get_page",
            "Read one zero-based page from the connected live session and mark the agent's presence on it.",
            schema(json!({"page": page_schema()}), &["page"]),
        ),
        tool(
            "update_text",
            "Replace the full text array of a zero-based page. Must include one string per existing text block; marks agent presence first.",
            schema(
                json!({
                    "page": page_schema(),
                    "texts": {"type": "array", "items": {"type": "string"}}
                }),
                &["page", "texts"],
            ),
        ),
        tool(
            "update_regions",
            "Replace the full region array of a zero-based page. Marks agent presence first.",
            schema(
                json!({
                    "page": page_schema(),
                    "regions": {"type": "array", "items": {"type": "object"}}
                }),
                &["page", "regions"],
            ),
        ),
        tool(
            "update_flow",
            "Replace the reading-flow array of a zero-based page. Marks agent presence first.",
            schema(
                json!({
                    "page": page_schema(),
                    "flow": {"type": "array", "items": {"type": "object"}}
                }),
                &["page", "flow"],
            ),
        ),
        tool(
            "edit_page",
            "Apply one structural page edit (merge, split or reclassify) to a zero-based page using the s2e Edit schema. Marks agent presence first.",
            schema(
                json!({
                    "page": page_schema(),
                    "edit": {"type": "object"}
                }),
                &["page", "edit"],
            ),
        ),
        tool(
            "text_box",
            "Recover the text inside a user-drawn rectangle on a zero-based page. The rect has x0, y0, x1 and y1 in PDF points. Marks agent presence first.",
            schema(
                json!({
                    "page": page_schema(),
                    "rect": {"type": "object"}
                }),
                &["page", "rect"],
            ),
        ),
        tool(
            "set_review",
            "Set the review status (pending, visited or resolved) of a zero-based page that has findings. Marks agent presence first.",
            schema(
                json!({
                    "page": page_schema(),
                    "status": {"type": "string", "enum": ["pending", "visited", "resolved"]}
                }),
                &["page", "status"],
            ),
        ),
        tool(
            "resolve_review",
            "Resolve every pending review page, or only pages with findings of the given kind, then return the review queue.",
            schema(json!({"kind": {"type": "string"}}), &[]),
        ),
        tool(
            "set_presence",
            "Report the agent's current zero-based page to the connected live session so the user sees it.",
            schema(json!({"page": page_schema()}), &["page"]),
        ),
        tool(
            "save",
            "Save the connected live session's project bundle now.",
            schema(json!({}), &[]),
        ),
        tool(
            "export",
            "Render the connected live session to an EPUB/CBZ output path on this machine. Prefer an absolute path.",
            schema(
                json!({"output": {"type": "string", "minLength": 1}}),
                &["output"],
            ),
        ),
    ]
}

pub(crate) fn connect_prompt() -> Value {
    json!({
        "name": "connect",
        "description": "Connect the agent to a live s2e instance by port and summarize the project.",
        "arguments": [{
            "name": "port",
            "description": "Port of the live s2e instance shown in the app inspector (for example 61898).",
            "required": true
        }]
    })
}

pub(crate) fn connect_prompt_result(port: u16) -> Value {
    json!({
        "description": "Connect to the live s2e session on the given port.",
        "resultType": "complete",
        "messages": [{
            "role": "user",
            "content": {
                "type": "text",
                "text": format!(
                    "Connect to the live s2e instance on port {port} by calling the `connect` tool with {{\"port\": {port}}}. Then report the connected project path and page count to the user, and load the relevant s2e skill if the task needs a workflow. Do not edit anything before confirming this is the right project."
                )
            }
        }]
    })
}

pub(crate) fn prompt_get(params: &Value) -> Result<Value, RpcError> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| RpcError::invalid_params("missing string parameter: name"))?;
    if name != "connect" {
        return Err(RpcError::invalid_params(format!("unknown prompt: {name}")));
    }
    let port_text = params
        .get("arguments")
        .and_then(|arguments| arguments.get("port"))
        .and_then(Value::as_str)
        .ok_or_else(|| {
            RpcError::invalid_params("prompt connect requires a string port argument")
        })?
        .trim();
    let port: u16 = port_text
        .parse()
        .ok()
        .filter(|port| *port != 0)
        .ok_or_else(|| {
            RpcError::invalid_params(
                "prompt connect requires a numeric port argument between 1 and 65535",
            )
        })?;
    Ok(connect_prompt_result(port))
}

pub(crate) fn call_tool(
    bridge: &mut Bridge,
    name: &str,
    arguments: &Value,
) -> Result<CallOutcome, RpcError> {
    if !arguments.is_object() {
        return Err(RpcError::invalid_params("tool arguments must be an object"));
    }
    if CONNECTED_TOOLS.contains(&name) {
        match bridge.take_change_notice() {
            Ok(Some(notice)) => return Ok(CallOutcome::Notice(notice)),
            Ok(None) => {}
            Err(message) => return Ok(CallOutcome::ToolError(message)),
        }
    }
    match name {
        "sessions_list" => {
            let sessions = score2ebook_core::sessions::live_sessions();
            let sessions = serde_json::to_value(sessions)
                .map_err(|error| RpcError::internal(format!("serializing sessions: {error}")))?;
            Ok(CallOutcome::Success(json!({ "sessions": sessions })))
        }
        "connect" => {
            let port = u16::try_from(require_integer(arguments, "port")?)
                .ok()
                .filter(|port| *port != 0)
                .ok_or_else(|| {
                    RpcError::invalid_params("port must be an integer between 1 and 65535")
                })?;
            Ok(outcome(bridge.connect(port)))
        }
        "get_meta" => Ok(outcome(bridge.request("GET", "/api/meta", None))),
        "get_review" => Ok(outcome(bridge.request("GET", "/api/review", None))),
        "get_page" => {
            let page = page_arg(arguments)?;
            Ok(outcome(page_after_presence(bridge, page, |bridge, path| {
                bridge.request("GET", path, None)
            })))
        }
        "update_text" => {
            let page = page_arg(arguments)?;
            let texts = arguments
                .get("texts")
                .and_then(Value::as_array)
                .ok_or_else(|| RpcError::invalid_params("missing array argument: texts"))?;
            let mut array = Vec::with_capacity(texts.len());
            for text in texts {
                let text = text
                    .as_str()
                    .ok_or_else(|| RpcError::invalid_params("texts must be an array of strings"))?;
                array.push(Value::String(text.to_owned()));
            }
            let body = Value::Array(array);
            Ok(outcome(page_after_presence(bridge, page, |bridge, path| {
                bridge.request("PUT", &format!("{path}/text"), Some(&body))
            })))
        }
        "update_regions" => {
            let page = page_arg(arguments)?;
            let regions = require_object_array(arguments, "regions")?;
            let body = Value::Array(regions.clone());
            Ok(outcome(page_after_presence(bridge, page, |bridge, path| {
                bridge.request("PUT", &format!("{path}/regions"), Some(&body))
            })))
        }
        "update_flow" => {
            let page = page_arg(arguments)?;
            let flow = require_object_array(arguments, "flow")?;
            let body = json!({ "flow": flow });
            Ok(outcome(page_after_presence(bridge, page, |bridge, path| {
                bridge.request("PUT", &format!("{path}/flow"), Some(&body))
            })))
        }
        "edit_page" => {
            let page = page_arg(arguments)?;
            let edit = arguments
                .get("edit")
                .filter(|value| value.is_object())
                .ok_or_else(|| RpcError::invalid_params("missing object argument: edit"))?
                .clone();
            Ok(outcome(page_after_presence(bridge, page, |bridge, path| {
                bridge.request("POST", &format!("{path}/edit"), Some(&edit))
            })))
        }
        "text_box" => {
            let page = page_arg(arguments)?;
            let rect = arguments
                .get("rect")
                .filter(|value| value.is_object())
                .ok_or_else(|| RpcError::invalid_params("missing object argument: rect"))?;
            let body = json!({ "rect": rect });
            Ok(outcome(page_after_presence(bridge, page, |bridge, path| {
                bridge.request("POST", &format!("{path}/text-box"), Some(&body))
            })))
        }
        "set_review" => {
            let page = page_arg(arguments)?;
            let status = require_string(arguments, "status")?;
            if !matches!(status, "pending" | "visited" | "resolved") {
                return Err(RpcError::invalid_params(
                    "status must be pending, visited or resolved",
                ));
            }
            let body = json!({ "status": status });
            Ok(outcome(page_after_presence(bridge, page, |bridge, path| {
                bridge.request("PUT", &format!("{path}/review"), Some(&body))
            })))
        }
        "resolve_review" => {
            let body = match arguments.get("kind") {
                None | Some(Value::Null) => json!({}),
                Some(Value::String(kind)) => json!({ "kind": kind }),
                Some(_) => return Err(RpcError::invalid_params("kind must be a string")),
            };
            Ok(outcome(
                bridge.request("POST", "/api/review/resolve", Some(&body)),
            ))
        }
        "set_presence" => {
            let page = page_arg(arguments)?;
            Ok(outcome(bridge.presence(page)))
        }
        "save" => Ok(outcome(
            bridge.request("POST", "/api/save", Some(&json!({}))),
        )),
        "export" => {
            let output = require_string(arguments, "output")?;
            if output.is_empty() {
                return Err(RpcError::invalid_params("output must not be empty"));
            }
            let body = json!({ "output": output });
            Ok(outcome(
                bridge.request("POST", "/api/export", Some(&body)),
            ))
        }
        other => Err(RpcError::invalid_params(format!("unknown tool: {other}"))),
    }
}

fn outcome(result: Result<Value, String>) -> CallOutcome {
    match result {
        Ok(value) => CallOutcome::Success(value),
        Err(message) => CallOutcome::ToolError(message),
    }
}

fn page_after_presence(
    bridge: &mut Bridge,
    page: u32,
    call: impl FnOnce(&mut Bridge, &str) -> Result<Value, String>,
) -> Result<Value, String> {
    bridge.presence(page)?;
    call(bridge, &format!("/api/page/{page}"))
}

fn require_integer(arguments: &Value, key: &str) -> Result<u64, RpcError> {
    arguments
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| RpcError::invalid_params(format!("missing or invalid integer argument: {key}")))
}

fn require_string<'a>(arguments: &'a Value, key: &str) -> Result<&'a str, RpcError> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| RpcError::invalid_params(format!("missing or invalid string argument: {key}")))
}

fn require_object_array<'a>(arguments: &'a Value, key: &str) -> Result<&'a Vec<Value>, RpcError> {
    let array = arguments
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| RpcError::invalid_params(format!("missing array argument: {key}")))?;
    if !array.iter().all(Value::is_object) {
        return Err(RpcError::invalid_params(format!(
            "{key} must be an array of objects"
        )));
    }
    Ok(array)
}

fn page_arg(arguments: &Value) -> Result<u32, RpcError> {
    let page = require_integer(arguments, "page")?;
    u32::try_from(page).map_err(|_| RpcError::invalid_params("page index is too large"))
}
