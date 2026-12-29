use std::io::Cursor;

use serde_json::{json, Value};

fn request(id: u64, method: &str, params: Value) -> Value {
    let input = format!(
        "{}\n",
        json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
    );
    let mut output = Vec::new();
    score2ebook_mcp::serve(Cursor::new(input.as_bytes()), &mut output).unwrap();
    let line = String::from_utf8(output).unwrap();
    let line = line.trim();
    assert!(!line.is_empty(), "no response for {method}");
    assert_eq!(line.lines().count(), 1);
    serde_json::from_str(line).unwrap()
}

#[test]
fn skills_list_has_complete_digested_manifests() {
    let response = request(1, "skills/list", json!({}));
    let result = &response["result"];
    assert_eq!(result["resultType"], "complete");
    assert!(result["ttlMs"].is_number());
    assert_eq!(result["cacheScope"], "public");
    let skills = result["skills"].as_array().unwrap();
    let names: Vec<&str> = skills
        .iter()
        .map(|s| s["frontmatter"]["name"].as_str().unwrap())
        .collect();
    for expected in [
        "score2ebook",
        "score2ebook-collab",
        "score2ebook-quality-review",
        "score2ebook-text-review",
        "score2ebook-visual-review",
        "score2ebook-slices",
        "score2ebook-merge",
        "score2ebook-translate",
        "score2ebook-book",
    ] {
        assert!(names.contains(&expected), "missing skill {expected}: {names:?}");
    }
    let description = |name: &str| {
        skills
            .iter()
            .find(|skill| skill["frontmatter"]["name"] == name)
            .unwrap_or_else(|| panic!("missing skill {name}"))["frontmatter"]["description"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert!(
        description("score2ebook-slices").contains("tomos"),
        "{}",
        description("score2ebook-slices")
    );
    assert!(
        description("score2ebook-merge").contains("merging"),
        "{}",
        description("score2ebook-merge")
    );
    assert!(
        description("score2ebook-translate").contains("<<traducción>>"),
        "{}",
        description("score2ebook-translate")
    );
    assert!(
        description("score2ebook-book")
            .to_lowercase()
            .contains("book"),
        "{}",
        description("score2ebook-book")
    );
    let book_skill = skills
        .iter()
        .find(|skill| skill["frontmatter"]["name"] == "score2ebook-book")
        .unwrap();
    let book_resources = book_skill["resources"].as_array().unwrap();
    assert!(
        book_resources
            .iter()
            .any(|r| r["uri"] == "skill://score2ebook-book/references/book-model.md"),
        "book skill missing model reference: {book_resources:?}"
    );
    for skill in skills {
        let name = skill["frontmatter"]["name"].as_str().unwrap();
        assert!(skill["frontmatter"]["description"].as_str().is_some_and(|d| !d.is_empty()));
        let uri = format!("skill://{name}/SKILL.md");
        assert_eq!(skill["uri"], uri);
        let resources = skill["resources"].as_array().unwrap();
        assert!(!resources.is_empty());
        let mut uris = std::collections::HashSet::new();
        for resource in resources {
            let uri = resource["uri"].as_str().unwrap();
            assert!(uris.insert(uri), "duplicate resource {uri}");
            let digest = resource["digest"].as_str().unwrap();
            assert!(digest.starts_with("sha256:") && digest.len() == 71, "{digest}");
            assert!(digest[7..].chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
            assert!(resource["size"].as_u64().unwrap() > 0);
        }
        assert!(uris.contains(&uri.as_str()), "missing own SKILL.md in {name}");
    }
}

#[test]
fn skills_get_matches_list_and_unknown_uri_is_invalid_params() {
    let listed = request(1, "skills/list", json!({}));
    let entry = listed["result"]["skills"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["frontmatter"]["name"] == "score2ebook")
        .unwrap()
        .clone();
    let got = request(2, "skills/get", json!({"uri": "skill://score2ebook/SKILL.md"}));
    assert_eq!(got["result"]["resultType"], "complete");
    assert_eq!(got["result"]["skill"], entry);
    let missing = request(3, "skills/get", json!({"uri": "skill://nope/SKILL.md"}));
    assert_eq!(missing["error"]["code"], -32602);
    let bad = request(4, "skills/get", json!({}));
    assert_eq!(bad["error"]["code"], -32602);
}

#[test]
fn resources_list_and_read_return_embedded_bytes() {
    let listed = request(1, "skills/list", json!({}));
    let resources = request(2, "resources/list", json!({}));
    assert_eq!(resources["result"]["resultType"], "complete");
    let listed_resources = resources["result"]["resources"].as_array().unwrap();
    let mut manifest = std::collections::HashMap::new();
    for skill in listed["result"]["skills"].as_array().unwrap() {
        for resource in skill["resources"].as_array().unwrap() {
            manifest.insert(
                resource["uri"].as_str().unwrap().to_string(),
                resource["size"].as_u64().unwrap(),
            );
        }
    }
    for resource in listed_resources {
        let uri = resource["uri"].as_str().unwrap();
        assert!(manifest.contains_key(uri), "unexpected resource {uri}");
        assert!(resource["name"].as_str().is_some());
        assert!(resource["mimeType"].as_str().is_some());
    }
    for uri in manifest.keys() {
        assert!(
            listed_resources.iter().any(|r| r["uri"] == uri.as_str()),
            "resource {uri} missing from resources/list"
        );
        let read = request(3, "resources/read", json!({"uri": uri}));
        let result = &read["result"];
        assert_eq!(result["resultType"], "complete");
        let content = &result["contents"][0];
        assert_eq!(content["uri"], uri.as_str());
        let text = content["text"].as_str().unwrap();
        assert_eq!(text.len() as u64, manifest[uri], "size mismatch for {uri}");
        if uri.ends_with("/SKILL.md") {
            assert!(
                text.starts_with("---\n") || text.starts_with("---\r\n"),
                "{uri}"
            );
        }
    }
    for (name, reference, keyword) in [
        (
            "score2ebook-slices",
            "references/series.md",
            "trailing_section",
        ),
        (
            "score2ebook-merge",
            "references/merge-checks.md",
            "--on-conflict",
        ),
        (
            "score2ebook-translate",
            "references/translation-workflow.md",
            "<<traducción>>",
        ),
        (
            "score2ebook-book",
            "references/book-model.md",
            "PageTextRepair",
        ),
    ] {
        let got = request(6, "skills/get", json!({"uri": format!("skill://{name}/SKILL.md")}));
        assert_eq!(got["result"]["resultType"], "complete", "{got}");
        let uri = format!("skill://{name}/{reference}");
        let read = request(7, "resources/read", json!({"uri": uri}));
        assert_eq!(read["result"]["resultType"], "complete", "{read}");
        let text = read["result"]["contents"][0]["text"].as_str().unwrap();
        assert!(text.contains(keyword), "{uri} missing {keyword}");
        let listed_skill = listed["result"]["skills"]
            .as_array()
            .unwrap()
            .iter()
            .find(|skill| skill["frontmatter"]["name"] == name)
            .unwrap();
        assert!(
            listed_skill["resources"]
                .as_array()
                .unwrap()
                .iter()
                .any(|resource| resource["uri"] == uri.as_str()),
            "{name} manifest missing {uri}"
        );
    }
    let unknown = request(4, "resources/read", json!({"uri": "skill://nope/SKILL.md"}));
    assert_eq!(unknown["error"]["code"], -32602);
    let missing = request(5, "resources/read", json!({}));
    assert_eq!(missing["error"]["code"], -32602);
}

#[test]
fn book_mode_guidance_reaches_tool_descriptions_and_instructions() {
    let tools = request(1, "tools/list", json!({}));
    let get_meta = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|tool| tool["name"] == "get_meta")
        .unwrap();
    let description = get_meta["description"].as_str().unwrap();
    assert!(description.contains("detection_mode"), "{description}");
    assert!(description.contains("book"), "{description}");

    let discover = request(2, "server/discover", json!({}));
    let instructions = discover["result"]["instructions"].as_str().unwrap();
    assert!(instructions.contains("book mode"), "{instructions}");
    assert!(instructions.contains("code"), "{instructions}");
    assert!(instructions.contains("formula"), "{instructions}");
    assert!(instructions.contains("not translated"), "{instructions}");
}
