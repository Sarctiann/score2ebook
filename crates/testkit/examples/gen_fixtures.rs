//! Writes every synthetic fixture as base64 into a JSON file, so the web
//! harness can open the exact same bytes without depending on Rust at run time.
//!
//! Usage: `cargo run -p score2ebook-testkit --example gen_fixtures -- <out.json>`

use std::collections::BTreeMap;

use score2ebook_testkit::{build_fixture, build_outline_fixture, FixtureKind};

fn encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let triple = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(ALPHABET[(triple >> 18) as usize & 63] as char);
        out.push(ALPHABET[(triple >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(triple >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[triple as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn main() {
    let out = std::env::args()
        .nth(1)
        .expect("usage: gen_fixtures <out.json>");

    let mut fixtures = BTreeMap::new();
    for kind in FixtureKind::ALL {
        let file = build_fixture(*kind);
        let bytes = std::fs::read(file.path()).unwrap();
        fixtures.insert(format!("{kind:?}"), encode(&bytes));
    }
    let outline = build_outline_fixture();
    fixtures.insert(
        "Outline".into(),
        encode(&std::fs::read(outline.path()).unwrap()),
    );

    std::fs::write(&out, serde_json::to_string_pretty(&fixtures).unwrap()).unwrap();
}
