//! Ordered, attributed journal of successful editor mutations.

use std::collections::VecDeque;

use serde::Serialize;

/// Keeps bounded memory while long sessions run.
pub const MAX_CHANGE_LOG: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangeEntry {
    pub seq: u64,
    pub at: u64,
    pub client: String,
    pub kind: String,
    pub page: Option<u32>,
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangeQuery {
    pub latest: u64,
    pub truncated: bool,
    pub changes: Vec<ChangeEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeSpec {
    pub kind: &'static str,
    pub page: Option<u32>,
    pub summary: String,
}

#[derive(Debug, Default)]
pub struct ChangeLog {
    entries: VecDeque<ChangeEntry>,
}

impl ChangeLog {
    pub fn record(&mut self, at: u64, client: &str, spec: ChangeSpec) -> u64 {
        let seq = self.entries.back().map_or(1, |entry| entry.seq + 1);
        if self.entries.len() >= MAX_CHANGE_LOG {
            self.entries.pop_front();
        }
        self.entries.push_back(ChangeEntry {
            seq,
            at,
            client: client.to_owned(),
            kind: spec.kind.to_owned(),
            page: spec.page,
            summary: spec.summary,
        });
        seq
    }

    pub fn latest(&self) -> u64 {
        self.entries.back().map_or(0, |entry| entry.seq)
    }

    pub fn query(&self, since: Option<u64>, exclude_client: Option<&str>) -> ChangeQuery {
        let latest = self.latest();
        let Some(since) = since else {
            return ChangeQuery {
                latest,
                truncated: false,
                changes: Vec::new(),
            };
        };
        let truncated = self
            .entries
            .front()
            .is_some_and(|entry| since.saturating_add(1) < entry.seq);
        let changes = self
            .entries
            .iter()
            .filter(|entry| {
                entry.seq > since
                    && exclude_client.is_none_or(|excluded| excluded != entry.client)
            })
            .cloned()
            .collect();
        ChangeQuery {
            latest,
            truncated,
            changes,
        }
    }
}

/// Builds the journal entry for a successful mutating request.
pub fn summarize(method: &str, path: &str, body: &[u8]) -> Option<ChangeSpec> {
    if method.eq_ignore_ascii_case("GET") {
        return None;
    }
    if let Some(rest) = path.strip_prefix("/api/page/") {
        let mut parts = rest.split('/');
        let index = parts.next()?.parse::<u32>().ok()?;
        let action = parts.next()?;
        if parts.next().is_some() {
            return None;
        }
        let (kind, verb) = match action {
            "text" => ("page.text", "text edited"),
            "regions" => ("page.regions", "regions changed"),
            "flow" => ("page.flow", "flow changed"),
            "review" => ("page.review", "review changed"),
            "edit" => ("page.edit", "page edit applied"),
            "text-box" => ("page.text_box", "text recovered from box"),
            "undo" => ("page.undo", "undo"),
            "redo" => ("page.redo", "redo"),
            _ => return None,
        };
        return Some(ChangeSpec {
            kind,
            page: Some(index),
            summary: format!("page index {index}: {verb}"),
        });
    }
    match path {
        "/api/presence" => {
            let value: Option<serde_json::Value> = serde_json::from_slice(body).ok();
            let client = value
                .as_ref()
                .and_then(|value| value.get("client"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("client");
            let page = value
                .as_ref()
                .and_then(|value| value.get("page"))
                .and_then(serde_json::Value::as_u64)
                .and_then(|page| u32::try_from(page).ok());
            let summary = match page {
                Some(page) => format!("presence updated for {client} (page index {page})"),
                None => format!("presence updated for {client}"),
            };
            Some(ChangeSpec {
                kind: "presence",
                page,
                summary,
            })
        }
        "/api/review/resolve" => Some(ChangeSpec {
            kind: "review.resolve",
            page: None,
            summary: "review queue resolved".to_owned(),
        }),
        "/api/settings" => Some(ChangeSpec {
            kind: "settings.set",
            page: None,
            summary: "settings changed".to_owned(),
        }),
        "/api/settings/save" => Some(ChangeSpec {
            kind: "settings.save",
            page: None,
            summary: "default settings saved".to_owned(),
        }),
        "/api/ui" => Some(ChangeSpec {
            kind: "ui",
            page: None,
            summary: "view state changed".to_owned(),
        }),
        "/api/save" => Some(ChangeSpec {
            kind: "save",
            page: None,
            summary: "project saved".to_owned(),
        }),
        "/api/export" => Some(ChangeSpec {
            kind: "export",
            page: None,
            summary: "output exported".to_owned(),
        }),
        "/api/detect" => Some(ChangeSpec {
            kind: "detect",
            page: None,
            summary: "re-detection started".to_owned(),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_assigns_increasing_sequence_and_keeps_fields() {
        let mut log = ChangeLog::default();
        let first = log.record(
            1000,
            "user",
            ChangeSpec {
                kind: "page.text",
                page: Some(12),
                summary: "page index 12: text edited".to_owned(),
            },
        );
        assert_eq!(first, 1);
        assert_eq!(log.latest(), 1);
        let query = log.query(Some(0), None);
        assert_eq!(query.latest, 1);
        assert!(!query.truncated);
        assert_eq!(query.changes.len(), 1);
        assert_eq!(query.changes[0].seq, 1);
        assert_eq!(query.changes[0].at, 1000);
        assert_eq!(query.changes[0].client, "user");
        assert_eq!(query.changes[0].kind, "page.text");
        assert_eq!(query.changes[0].page, Some(12));
        assert_eq!(query.changes[0].summary, "page index 12: text edited");

        let second = log.record(
            1001,
            "user",
            ChangeSpec {
                kind: "save",
                page: None,
                summary: "project saved".to_owned(),
            },
        );
        assert_eq!(second, 2);
        assert_eq!(log.latest(), 2);
    }

    #[test]
    fn query_without_since_is_empty_and_reports_latest() {
        let mut log = ChangeLog::default();
        log.record(
            1,
            "user",
            ChangeSpec {
                kind: "settings.set",
                page: None,
                summary: "settings changed".to_owned(),
            },
        );
        log.record(
            2,
            "user",
            ChangeSpec {
                kind: "save",
                page: None,
                summary: "project saved".to_owned(),
            },
        );
        let query = log.query(None, None);
        assert_eq!(query.latest, 2);
        assert!(!query.truncated);
        assert!(query.changes.is_empty());
    }

    #[test]
    fn query_excludes_caller_but_keeps_latest() {
        let mut log = ChangeLog::default();
        for (client, kind) in [("user", "settings.set"), ("mcp-1", "save"), ("user", "export")] {
            log.record(
                10,
                client,
                ChangeSpec {
                    kind,
                    page: None,
                    summary: kind.to_owned(),
                },
            );
        }
        let query = log.query(Some(0), Some("mcp-1"));
        assert_eq!(query.latest, 3);
        let summaries: Vec<&str> = query.changes.iter().map(|c| c.summary.as_str()).collect();
        assert_eq!(summaries, vec!["settings.set", "export"]);
    }

    #[test]
    fn query_reports_truncation_after_eviction() {
        let mut log = ChangeLog::default();
        for index in 0..=MAX_CHANGE_LOG {
            log.record(
                index as u64,
                "user",
                ChangeSpec {
                    kind: "ui",
                    page: None,
                    summary: format!("change {index}"),
                },
            );
        }
        let query = log.query(Some(0), None);
        assert!(query.truncated);
        assert_eq!(query.changes.len(), MAX_CHANGE_LOG);
        assert_eq!(query.changes[0].seq, 2);
        assert_eq!(query.latest, (MAX_CHANGE_LOG + 1) as u64);

        let fresh = log.query(Some(1), None);
        assert!(!fresh.truncated);
        assert_eq!(fresh.changes.len(), MAX_CHANGE_LOG);
    }

    #[test]
    fn summarize_covers_all_mutating_routes_and_ignores_gets() {
        let cases: &[(&str, &str, &[u8], Option<u32>, &str, &str)] = &[
            ("PUT", "/api/page/3/text", &[], Some(3), "page.text", "page index 3: text edited"),
            ("PUT", "/api/page/3/regions", &[], Some(3), "page.regions", "page index 3: regions changed"),
            ("PUT", "/api/page/3/flow", &[], Some(3), "page.flow", "page index 3: flow changed"),
            ("PUT", "/api/page/3/review", &[], Some(3), "page.review", "page index 3: review changed"),
            ("POST", "/api/page/3/edit", &[], Some(3), "page.edit", "page index 3: page edit applied"),
            ("POST", "/api/page/3/text-box", &[], Some(3), "page.text_box", "page index 3: text recovered from box"),
            ("POST", "/api/page/3/undo", &[], Some(3), "page.undo", "page index 3: undo"),
            ("POST", "/api/page/3/redo", &[], Some(3), "page.redo", "page index 3: redo"),
            ("POST", "/api/review/resolve", &[], None, "review.resolve", "review queue resolved"),
            ("PUT", "/api/settings", &[], None, "settings.set", "settings changed"),
            ("POST", "/api/settings/save", &[], None, "settings.save", "default settings saved"),
            ("PUT", "/api/ui", &[], None, "ui", "view state changed"),
            ("POST", "/api/save", &[], None, "save", "project saved"),
            ("POST", "/api/export", &[], None, "export", "output exported"),
            ("POST", "/api/detect", &[], None, "detect", "re-detection started"),
        ];
        for (method, path, body, page, kind, summary) in cases {
            let spec = summarize(method, path, body)
                .unwrap_or_else(|| panic!("missing summary for {method} {path}"));
            assert_eq!(spec.kind, *kind);
            assert_eq!(spec.page, *page);
            assert_eq!(spec.summary, *summary);
        }

        let presence = br#"{"client":"user","page":4}"#;
        let spec = summarize("PUT", "/api/presence", presence).unwrap();
        assert_eq!(spec.kind, "presence");
        assert_eq!(spec.page, Some(4));
        assert_eq!(spec.summary, "presence updated for user (page index 4)");

        let spec = summarize("PUT", "/api/presence", b"not json").unwrap();
        assert_eq!(spec.kind, "presence");
        assert!(spec.summary.starts_with("presence updated for "));

        assert!(summarize("GET", "/api/page/3/text", &[]).is_none());
        assert!(summarize("POST", "/api/unknown", &[]).is_none());
    }
}
