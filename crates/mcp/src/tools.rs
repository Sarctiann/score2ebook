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
    "split_project",
    "merge_projects",
    "update_translation",
    "update_page_translation",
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
            "Read metadata for the connected live session: pages, review counts, presence, progress, settings (including detection_mode: auto, music or book), paths, source/bundle paths, and slice/translation metadata (series and translation).",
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
            "Apply one structural page edit (merge, split, reclassify or add_translation) to a zero-based page using the s2e Edit schema. Marks agent presence first.",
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
        tool(
            "split_project",
            "Split the connected live project into progressive .S2E slices in out_dir. pages_per_slice is the target budget; count stops after N slices; start_page is a zero-based physical page; previous continues from a previous slice bundle.",
            schema(
                json!({
                    "out_dir": {"type": "string", "minLength": 1},
                    "pages_per_slice": {"type": "integer", "minimum": 1},
                    "count": {"type": "integer", "minimum": 1},
                    "start_page": {"type": "integer", "minimum": 0},
                    "previous": {"type": "string", "minLength": 1}
                }),
                &["out_dir", "pages_per_slice"],
            ),
        ),
        tool(
            "merge_projects",
            "Merge .S2E slice bundles into one plain .S2E project. Verifies series identity and source PDF hashes; force accepts a source mismatch and on_conflict chooses first or last for divergent overlap pages.",
            schema(
                json!({
                    "inputs": {
                        "type": "array",
                        "items": {"type": "string"},
                        "minItems": 1
                    },
                    "out": {"type": "string", "minLength": 1},
                    "force": {"type": "boolean"},
                    "on_conflict": {"type": "string", "enum": ["error", "first", "last"]}
                }),
                &["inputs", "out"],
            ),
        ),
        tool(
            "update_translation",
            "Set the connected slice's translation metadata (source and target BCP-47 languages, optional source bundle and status). Updates settings and series language to the target.",
            schema(
                json!({
                    "source_language": {"type": "string", "minLength": 1},
                    "target_language": {"type": "string", "minLength": 1},
                    "source_bundle": {"type": "string", "minLength": 1},
                    "status": {"type": "string", "enum": ["in_progress", "complete"]}
                }),
                &["source_language", "target_language"],
            ),
        ),
        tool(
            "update_page_translation",
            "Set one zero-based page's translation status and optionally mark text block ids as translated for the project's target language. Marks agent presence first.",
            schema(
                json!({
                    "page": page_schema(),
                    "status": {"type": "string", "enum": ["pending", "in_progress", "translated"]},
                    "blocks": {
                        "type": "array",
                        "items": {"type": "integer", "minimum": 0}
                    }
                }),
                &["page", "status"],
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
        "split_project" => {
            let out_dir = require_string(arguments, "out_dir")?;
            if out_dir.is_empty() {
                return Err(RpcError::invalid_params("out_dir must not be empty"));
            }
            let pages_per_slice = require_integer(arguments, "pages_per_slice")?;
            if pages_per_slice == 0 {
                return Err(RpcError::invalid_params(
                    "pages_per_slice must be at least 1",
                ));
            }
            let pages_per_slice = u32::try_from(pages_per_slice)
                .map_err(|_| RpcError::invalid_params("pages_per_slice is too large"))?;
            let mut body = json!({
                "out_dir": out_dir,
                "pages_per_slice": pages_per_slice
            });
            if let Some(count) = optional_integer(arguments, "count")? {
                if count == 0 {
                    return Err(RpcError::invalid_params("count must be at least 1"));
                }
                let count = u32::try_from(count)
                    .map_err(|_| RpcError::invalid_params("count is too large"))?;
                body["count"] = json!(count);
            }
            if let Some(start_page) = optional_integer(arguments, "start_page")? {
                let start_page = u32::try_from(start_page)
                    .map_err(|_| RpcError::invalid_params("start_page is too large"))?;
                body["start_page"] = json!(start_page);
            }
            if let Some(previous) = optional_string(arguments, "previous")? {
                if previous.is_empty() {
                    return Err(RpcError::invalid_params("previous must not be empty"));
                }
                body["previous"] = json!(previous);
            }
            Ok(outcome(bridge.request("POST", "/api/split", Some(&body))))
        }
        "merge_projects" => {
            let inputs = require_string_array(arguments, "inputs")?;
            if inputs.is_empty() {
                return Err(RpcError::invalid_params("inputs must not be empty"));
            }
            let out = require_string(arguments, "out")?;
            if out.is_empty() {
                return Err(RpcError::invalid_params("out must not be empty"));
            }
            let mut body = json!({ "inputs": inputs, "out": out });
            if let Some(force) = optional_bool(arguments, "force")? {
                body["force"] = json!(force);
            }
            if let Some(on_conflict) = optional_string(arguments, "on_conflict")? {
                if !matches!(on_conflict, "error" | "first" | "last") {
                    return Err(RpcError::invalid_params(
                        "on_conflict must be error, first or last",
                    ));
                }
                body["on_conflict"] = json!(on_conflict);
            }
            Ok(outcome(bridge.request("POST", "/api/merge", Some(&body))))
        }
        "update_translation" => {
            let source_language = require_string(arguments, "source_language")?;
            let target_language = require_string(arguments, "target_language")?;
            let mut body = json!({
                "source_language": source_language,
                "target_language": target_language
            });
            if let Some(source_bundle) = optional_string(arguments, "source_bundle")? {
                body["source_bundle"] = json!(source_bundle);
            }
            if let Some(status) = optional_string(arguments, "status")? {
                if !matches!(status, "in_progress" | "complete") {
                    return Err(RpcError::invalid_params(
                        "status must be in_progress or complete",
                    ));
                }
                body["status"] = json!(status);
            }
            Ok(outcome(
                bridge.request("PUT", "/api/translation", Some(&body)),
            ))
        }
        "update_page_translation" => {
            let page = page_arg(arguments)?;
            let status = require_string(arguments, "status")?;
            if !matches!(status, "pending" | "in_progress" | "translated") {
                return Err(RpcError::invalid_params(
                    "status must be pending, in_progress or translated",
                ));
            }
            let mut body = json!({ "status": status });
            if let Some(blocks) = optional_u32_array(arguments, "blocks")? {
                body["blocks"] = json!(blocks);
            }
            Ok(outcome(page_after_presence(bridge, page, |bridge, path| {
                bridge.request("PUT", &format!("{path}/translation"), Some(&body))
            })))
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

fn optional_integer(arguments: &Value, key: &str) -> Result<Option<u64>, RpcError> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(Some)
            .ok_or_else(|| RpcError::invalid_params(format!("invalid integer argument: {key}"))),
    }
}

fn optional_string<'a>(arguments: &'a Value, key: &str) -> Result<Option<&'a str>, RpcError> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.as_str())),
        Some(_) => Err(RpcError::invalid_params(format!(
            "invalid string argument: {key}"
        ))),
    }
}

fn optional_bool(arguments: &Value, key: &str) -> Result<Option<bool>, RpcError> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(_) => Err(RpcError::invalid_params(format!(
            "invalid boolean argument: {key}"
        ))),
    }
}

fn require_string_array<'a>(arguments: &'a Value, key: &str) -> Result<Vec<&'a str>, RpcError> {
    let array = arguments
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| RpcError::invalid_params(format!("missing array argument: {key}")))?;
    let mut out = Vec::with_capacity(array.len());
    for item in array {
        let value = item
            .as_str()
            .ok_or_else(|| RpcError::invalid_params(format!("{key} must be an array of strings")))?;
        out.push(value);
    }
    Ok(out)
}

fn optional_u32_array(arguments: &Value, key: &str) -> Result<Option<Vec<u32>>, RpcError> {
    match arguments.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let value = item.as_u64().ok_or_else(|| {
                    RpcError::invalid_params(format!(
                        "{key} must be an array of non-negative integers"
                    ))
                })?;
                let value = u32::try_from(value).map_err(|_| {
                    RpcError::invalid_params(format!("{key} entry is too large"))
                })?;
                out.push(value);
            }
            Ok(Some(out))
        }
        Some(_) => Err(RpcError::invalid_params(format!(
            "{key} must be an array of integers"
        ))),
    }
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
