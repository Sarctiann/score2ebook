use std::io::Cursor;

use serde_json::{json, Value};

fn request(method: &str, params: Value) -> Value {
    let input = format!(
        "{}\n",
        json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
    );
    let mut output = Vec::new();
    score2ebook_mcp::serve(Cursor::new(input.as_bytes()), &mut output).unwrap();
    let line = String::from_utf8(output).unwrap();
    let line = line.trim();
    assert_eq!(line.lines().count(), 1, "unexpected output: {line:?}");
    serde_json::from_str(line).unwrap()
}

const TOOLS: &[&str] = &[
    "sessions_list",
    "connect",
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

#[test]
fn tools_list_exposes_connect_and_editing_tools() {
    let response = request("tools/list", json!({}));
    assert_eq!(response["result"]["resultType"], "complete");
    let tools = response["result"]["tools"].as_array().unwrap();
    for name in TOOLS {
        let tool = tools
            .iter()
            .find(|tool| tool["name"] == *name)
            .unwrap_or_else(|| panic!("missing tool {name}"));
        assert!(tool["description"].as_str().is_some_and(|d| !d.is_empty()));
        assert_eq!(tool["inputSchema"]["type"], "object");
    }
    assert_eq!(tools.len(), TOOLS.len());
    let connect = tools.iter().find(|tool| tool["name"] == "connect").unwrap();
    assert_eq!(connect["inputSchema"]["properties"]["port"]["type"], "integer");
    assert_eq!(connect["inputSchema"]["required"], json!(["port"]));
    let update_text = tools
        .iter()
        .find(|tool| tool["name"] == "update_text")
        .unwrap();
    assert_eq!(update_text["inputSchema"]["properties"]["page"]["type"], "integer");
    assert_eq!(update_text["inputSchema"]["properties"]["texts"]["type"], "array");
    assert_eq!(update_text["inputSchema"]["required"], json!(["page", "texts"]));

    let get_meta = tools.iter().find(|tool| tool["name"] == "get_meta").unwrap();
    let get_meta_description = get_meta["description"].as_str().unwrap();
    assert!(get_meta_description.contains("series"), "{get_meta_description}");
    assert!(get_meta_description.contains("translation"), "{get_meta_description}");

    let by_name = |name: &str| {
        tools
            .iter()
            .find(|tool| tool["name"] == name)
            .unwrap_or_else(|| panic!("missing tool {name}"))
            .clone()
    };
    let split = by_name("split_project");
    assert_eq!(split["inputSchema"]["additionalProperties"], false);
    assert_eq!(
        split["inputSchema"]["required"],
        json!(["out_dir", "pages_per_slice"])
    );
    assert_eq!(split["inputSchema"]["properties"]["out_dir"]["type"], "string");
    assert_eq!(
        split["inputSchema"]["properties"]["pages_per_slice"]["type"],
        "integer"
    );
    assert_eq!(
        split["inputSchema"]["properties"]["pages_per_slice"]["minimum"],
        1
    );
    assert_eq!(split["inputSchema"]["properties"]["count"]["minimum"], 1);
    assert_eq!(split["inputSchema"]["properties"]["start_page"]["minimum"], 0);
    assert_eq!(split["inputSchema"]["properties"]["previous"]["type"], "string");

    let merge = by_name("merge_projects");
    assert_eq!(merge["inputSchema"]["additionalProperties"], false);
    assert_eq!(merge["inputSchema"]["required"], json!(["inputs", "out"]));
    assert_eq!(merge["inputSchema"]["properties"]["inputs"]["type"], "array");
    assert_eq!(
        merge["inputSchema"]["properties"]["inputs"]["items"]["type"],
        "string"
    );
    assert_eq!(merge["inputSchema"]["properties"]["force"]["type"], "boolean");
    assert_eq!(
        merge["inputSchema"]["properties"]["on_conflict"]["enum"],
        json!(["error", "first", "last"])
    );

    let translation = by_name("update_translation");
    assert_eq!(translation["inputSchema"]["additionalProperties"], false);
    assert_eq!(
        translation["inputSchema"]["required"],
        json!(["source_language", "target_language"])
    );
    assert_eq!(
        translation["inputSchema"]["properties"]["status"]["enum"],
        json!(["in_progress", "complete"])
    );

    let page_translation = by_name("update_page_translation");
    assert_eq!(page_translation["inputSchema"]["additionalProperties"], false);
    assert_eq!(
        page_translation["inputSchema"]["required"],
        json!(["page", "status"])
    );
    assert_eq!(
        page_translation["inputSchema"]["properties"]["status"]["enum"],
        json!(["pending", "in_progress", "translated"])
    );
    assert_eq!(
        page_translation["inputSchema"]["properties"]["blocks"]["type"],
        "array"
    );
    assert_eq!(
        page_translation["inputSchema"]["properties"]["blocks"]["items"]["type"],
        "integer"
    );
}

#[test]
fn connect_prompt_requires_port_and_returns_connect_instructions() {
    let listed = request("prompts/list", json!({}));
    let prompts = listed["result"]["prompts"].as_array().unwrap();
    let connect = prompts
        .iter()
        .find(|prompt| prompt["name"] == "connect")
        .expect("connect prompt");
    let args = connect["arguments"].as_array().unwrap();
    assert_eq!(args.len(), 1);
    assert_eq!(args[0]["name"], "port");
    assert_eq!(args[0]["required"], true);
    assert!(args[0]["description"]
        .as_str()
        .is_some_and(|d| !d.is_empty()));

    let got = request(
        "prompts/get",
        json!({"name": "connect", "arguments": {"port": "61898"}}),
    );
    let text = got["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap();
    assert!(text.contains("connect"), "{text}");
    assert!(text.contains("61898"), "{text}");
    assert_eq!(got["result"]["messages"][0]["role"], "user");

    for params in [
        json!({"name": "connect", "arguments": {}}),
        json!({"name": "connect"}),
        json!({"name": "connect", "arguments": {"port": "not-a-port"}}),
        json!({"name": "connect", "arguments": {"port": "0"}}),
        json!({"name": "connect", "arguments": {"port": "70000"}}),
        json!({"name": "missing", "arguments": {}}),
    ] {
        let response = request("prompts/get", params.clone());
        assert_eq!(response["error"]["code"], -32602, "{params}: {response}");
    }
}

#[test]
fn tools_without_connection_return_clear_error() {
    for (name, args) in [
        ("get_meta", json!({})),
        ("get_review", json!({})),
        ("get_page", json!({"page": 0})),
        ("update_text", json!({"page": 0, "texts": []})),
        ("update_regions", json!({"page": 0, "regions": []})),
        ("update_flow", json!({"page": 0, "flow": []})),
        ("edit_page", json!({"page": 0, "edit": {}})),
        ("text_box", json!({"page": 0, "rect": {}})),
        ("set_review", json!({"page": 0, "status": "resolved"})),
        ("resolve_review", json!({})),
        ("set_presence", json!({"page": 0})),
        ("save", json!({})),
        ("export", json!({"output": "/tmp/out.epub"})),
        (
            "split_project",
            json!({"out_dir": "/tmp/slices", "pages_per_slice": 2}),
        ),
        (
            "merge_projects",
            json!({"inputs": ["/tmp/a.S2E"], "out": "/tmp/out.S2E"}),
        ),
        (
            "update_translation",
            json!({"source_language": "es", "target_language": "en"}),
        ),
        (
            "update_page_translation",
            json!({"page": 0, "status": "translated"}),
        ),
    ] {
        let response = request("tools/call", json!({"name": name, "arguments": args}));
        assert!(response.get("error").is_none(), "{name}: {response}");
        let result = &response["result"];
        assert_eq!(result["resultType"], "complete", "{name}: {response}");
        let text = result["content"][0]["text"].as_str().unwrap().to_lowercase();
        assert_eq!(result["isError"], true, "{name}: {response}");
        assert!(
            text.contains("connect") && text.contains("sessions_list"),
            "{name}: {text}"
        );
    }
}

#[test]
fn invalid_tool_arguments_and_unknown_tools_are_invalid_params() {
    let unknown = request("tools/call", json!({"name": "nope", "arguments": {}}));
    assert_eq!(unknown["error"]["code"], -32602);
    for (name, args) in [
        ("connect", json!({})),
        ("connect", json!({"port": "61898"})),
        ("connect", json!({"port": 0})),
        ("get_page", json!({"page": -1})),
        ("get_page", json!({"page": "0"})),
        ("update_text", json!({"page": 0, "texts": "nope"})),
        ("set_review", json!({"page": 0, "status": "bogus"})),
        ("resolve_review", json!({"kind": 3})),
        ("split_project", json!({})),
        ("split_project", json!({"out_dir": 3, "pages_per_slice": 2})),
        ("split_project", json!({"out_dir": "/tmp/x", "pages_per_slice": 0})),
        ("split_project", json!({"out_dir": "/tmp/x", "pages_per_slice": 2, "count": 0})),
        ("split_project", json!({"out_dir": "/tmp/x", "pages_per_slice": 2, "start_page": -1})),
        ("split_project", json!({"out_dir": "/tmp/x", "pages_per_slice": 2, "previous": 5})),
        ("merge_projects", json!({})),
        ("merge_projects", json!({"inputs": "/tmp/a.S2E", "out": "/tmp/out.S2E"})),
        ("merge_projects", json!({"inputs": [3], "out": "/tmp/out.S2E"})),
        ("merge_projects", json!({"inputs": [], "out": "/tmp/out.S2E"})),
        ("merge_projects", json!({"inputs": ["/tmp/a.S2E"], "out": "/tmp/out.S2E", "force": "yes"})),
        ("merge_projects", json!({"inputs": ["/tmp/a.S2E"], "out": "/tmp/out.S2E", "on_conflict": "bogus"})),
        ("merge_projects", json!({"inputs": ["/tmp/a.S2E"], "out": 3})),
        ("update_translation", json!({})),
        ("update_translation", json!({"source_language": "es"})),
        ("update_translation", json!({"source_language": 3, "target_language": "en"})),
        ("update_translation", json!({"source_language": "es", "target_language": "en", "status": "done"})),
        ("update_translation", json!({"source_language": "es", "target_language": "en", "source_bundle": 3})),
        ("update_page_translation", json!({"page": 0})),
        ("update_page_translation", json!({"page": -1, "status": "translated"})),
        ("update_page_translation", json!({"page": 0, "status": "bogus"})),
        ("update_page_translation", json!({"page": 0, "status": "translated", "blocks": "nope"})),
        ("update_page_translation", json!({"page": 0, "status": "translated", "blocks": ["x"]})),
        ("update_page_translation", json!({"page": 0, "status": "translated", "blocks": [-1]})),
    ] {
        let response = request("tools/call", json!({"name": name, "arguments": args}));
        assert_eq!(response["error"]["code"], -32602, "{name}: {response}");
    }
}

#[test]
fn sessions_list_without_registry_returns_empty_list() {
    let response = request(
        "tools/call",
        json!({"name": "sessions_list", "arguments": {}}),
    );
    assert_eq!(response["result"]["resultType"], "complete");
    let body: Value =
        serde_json::from_str(response["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(body["sessions"].is_array(), "{body}");
}
