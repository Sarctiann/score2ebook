//! The desktop app's detection output, frozen.
//!
//! Every later change to the web client is checked against this file. A
//! difference here means the shipped desktop app would produce different
//! regions, so it must be a deliberate, reviewed decision — never a fix for a
//! test. Regenerate only with `S2E_BLESS=1` after reviewing the diff.
//!
//! The snapshot is the macOS reference. Text boxes follow the system fonts
//! MuPDF resolves, so Linux and Windows produce slightly different rects for
//! the same fixtures; the exact guard stays on the reference platform.

#![cfg(target_os = "macos")]

use serde_json::{json, Value};
use score2ebook_core::model::Document;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect, Options};
use score2ebook_testkit::{build_fixture, build_outline_fixture, FixtureKind};

fn round(value: f32) -> f64 {
    (value as f64 * 100.0).round() / 100.0
}

fn describe(doc: &Document) -> Value {
    json!({
        "pages": doc.pages.iter().map(|page| json!({
            "index": page.index,
            "kind": format!("{:?}", page.kind),
            "regions": page.regions.iter().map(|region| json!({
                "rect": [round(region.rect.x0), round(region.rect.y0),
                         round(region.rect.x1), round(region.rect.y1)],
                "caption": region.caption,
                "system_ids": region.system_ids,
                "angle_deg": region.angle_deg.map(round),
            })).collect::<Vec<_>>(),
            "systems": page.systems.iter().map(|system| json!({
                "angle_deg": round(system.angle_deg),
                "staves": system.staves.len(),
            })).collect::<Vec<_>>(),
            "absorbed_blocks": page.absorbed_blocks,
            "findings": page.findings.len(),
        })).collect::<Vec<_>>(),
        "chapters": doc.chapters.iter().map(|chapter| json!({
            "page": chapter.page,
            "title": chapter.title,
        })).collect::<Vec<_>>(),
    })
}

#[test]
fn fixtures_match_the_frozen_detection() {
    let mut fixtures = serde_json::Map::new();
    for kind in FixtureKind::ALL {
        let file = build_fixture(*kind);
        let pdf = PdfDoc::open(file.path()).unwrap();
        let doc = detect(&pdf, &Options::default()).unwrap();
        fixtures.insert(format!("{kind:?}"), describe(&doc));
    }
    let outline = build_outline_fixture();
    let pdf = PdfDoc::open(outline.path()).unwrap();
    fixtures.insert(
        "Outline".into(),
        describe(&detect(&pdf, &Options::default()).unwrap()),
    );
    let actual = Value::Object(fixtures);

    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/fixtures.json");
    if std::env::var_os("S2E_BLESS").is_some() {
        std::fs::write(&path, serde_json::to_string_pretty(&actual).unwrap()).unwrap();
        return;
    }
    let expected: Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("golden file")).unwrap();
    assert_eq!(actual, expected, "native detection output changed");
}
