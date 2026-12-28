use std::io::Cursor;

use serde_json::{json, Value};

fn run(lines: &[&str]) -> Vec<Value> {
    let input = lines.join("\n") + "\n";
    let mut output = Vec::new();
    score2ebook_mcp::serve(Cursor::new(input.as_bytes()), &mut output).unwrap();
    String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|e| panic!("invalid JSON line {line:?}: {e}")))
        .collect()
}

#[test]
fn server_discover_returns_modern_capabilities_and_identity() {
    let line = r#"{"jsonrpc":"2.0","id":1,"method":"server/discover","params":{}}"#;
    let out = run(&[line]);
    assert_eq!(out.len(), 1);
    let result = &out[0]["result"];
    assert_eq!(out[0]["id"], 1);
    assert_eq!(result["resultType"], "complete");
    assert!(result["supportedVersions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "2026-07-28"));
    for key in ["tools", "prompts", "resources"] {
        assert!(result["capabilities"][key].is_object(), "missing capability {key}");
    }
    assert!(result["capabilities"]["extensions"]["io.modelcontextprotocol/skills"].is_object());
    assert_eq!(
        result["_meta"]["io.modelcontextprotocol/serverInfo"]["name"],
        "s2e"
    );
    let instructions = result["instructions"].as_str().unwrap();
    assert!(!instructions.is_empty());
    assert!(instructions.contains("series"), "{instructions}");
    assert!(instructions.contains("<<traducción>>"), "{instructions}");
    assert!(result["ttlMs"].is_number());
    assert_eq!(result["cacheScope"], "public");
}

#[test]
fn legacy_initialize_and_ping_work() {
    let init = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-11-25",
            "capabilities": {},
            "clientInfo": {"name": "test", "version": "1"}
        }
    })
    .to_string();
    let notification = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    let ping = r#"{"jsonrpc":"2.0","id":2,"method":"ping","params":{}}"#;
    let out = run(&[&init, notification, ping]);
    assert_eq!(out.len(), 2, "{out:?}");
    assert_eq!(out[0]["id"], 1);
    assert_eq!(out[0]["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(out[0]["result"]["serverInfo"]["name"], "s2e");
    assert!(out[0]["result"]["capabilities"]["tools"].is_object());
    assert_eq!(out[1]["id"], 2);
    assert_eq!(out[1]["result"], json!({}));
}

#[test]
fn invalid_json_parse_error_and_unknown_method_keep_session_alive() {
    let unknown = r#"{"jsonrpc":"2.0","id":1,"method":"unknown/method","params":{}}"#;
    let ping = r#"{"jsonrpc":"2.0","id":2,"method":"ping","params":{}}"#;
    let out = run(&["{", unknown, ping]);
    assert_eq!(out.len(), 3, "{out:?}");
    assert_eq!(out[0]["error"]["code"], -32700);
    assert!(out[0]["id"].is_null());
    assert_eq!(out[1]["id"], 1);
    assert_eq!(out[1]["error"]["code"], -32601);
    assert_eq!(out[2]["id"], 2);
    assert_eq!(out[2]["result"], json!({}));
}
