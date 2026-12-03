use std::path::Path;

use score2ebook_core::model::PageKind;
use score2ebook_core::pdf::PdfDoc;
use score2ebook_core::pipeline::{detect_pages, render_all, Options};
use score2ebook_core::selection::PageSelection;

/// Acceptance against a real scanned book. Gated: runs only when
/// `SCORE2EBOOK_SCAN_CORPUS` points at a scanned music-theory PDF.
#[test]
fn converts_a_sample_of_a_scanned_book() {
    let Ok(path) = std::env::var("SCORE2EBOOK_SCAN_CORPUS") else {
        return;
    };
    let started = std::time::Instant::now();
    let pdf = PdfDoc::open(Path::new(&path)).unwrap();
    let selection = PageSelection::parse("25-35").unwrap();
    let doc = detect_pages(&pdf, &Options::default(), Some(&selection)).unwrap();
    let elapsed = started.elapsed();

    assert!(
        doc.pages.iter().all(|page| page.kind == PageKind::Scanned),
        "sample contains a vector page"
    );

    let with_text = doc
        .pages
        .iter()
        .filter(|page| !page.text.is_empty())
        .count();
    let with_regions = doc
        .pages
        .iter()
        .filter(|page| !page.regions.is_empty())
        .count();
    let text: String = doc
        .pages
        .iter()
        .flat_map(|page| &page.text)
        .map(|block| block.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();

    assert!(with_text >= 6, "{with_text} pages with text");
    assert!(with_regions >= 3, "{with_regions} pages with regions");
    assert!(
        ["musica", "acorde", "escala"]
            .iter()
            .any(|word| text.contains(word)),
        "no Spanish music vocabulary found"
    );

    let crops = render_all(&pdf, &doc, &Options::default()).unwrap();
    assert!(!crops.is_empty());
    for (id, crop) in &crops {
        // A narrow region is capped at 1.5× its native width, so it can land
        // below the 1400 px target; it must never exceed it.
        assert!(
            (800..=1400).contains(&crop.width()),
            "crop {id} is {} px wide",
            crop.width()
        );
    }
    assert!(
        crops.iter().any(|(_, crop)| crop.width() == 1400),
        "no crop reached the target width"
    );

    println!(
        "{} pages, {} regions, {} crops, {:?}",
        doc.pages.len(),
        with_regions,
        crops.len(),
        elapsed
    );
}
