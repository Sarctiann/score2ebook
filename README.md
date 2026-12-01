# score2ebook

Convert music-theory PDFs into reflowable EPUB 3 where body text stays text and
every musical system becomes a grayscale image.

Target: 6" Android e-ink (Bigme) reading with Moon+ Reader.

## Status

Phase 1 executed and green: workspace, MuPDF wrapper, detection pipeline,
EPUB 3 and CBZ writers, CLI. `cargo test --workspace` passes; the gated
real-corpus test passes against *the born-digital book*.

```bash
cargo run --release -p score2ebook-cli -- convert book.pdf --out book.epub --format both --report report.json
```

Always convert with `--release`: the pixel loops are ~20× slower in a debug
build (22 minutes instead of ~5 for a 537-page book).

- Design: `docs/superpowers/specs/2026-12-01-score2ebook-design.md`
- Phase 1 plan: `docs/superpowers/plans/2026-12-01-score2ebook-phase1.md`
- Phase 2 (scanned books) and Phase 3 (review UI + Tauri) get their own plans.

## The rule this project is built around

Content belongs to the image by context, not by type. Chord symbols, lyrics,
dynamics, rehearsal marks, fingerings and note names live inside the staff crop.
Only surrounding prose (and the "Ejemplo 3-31" caption) stays as text.

## Decisions already made

- Rust, single Cargo workspace; MuPDF behind a wrapper (AGPL is acceptable while
  this stays personal; swap to pdfium if it is ever distributed).
- Per-system crops, merging short systems that fit one screen.
- Deterministic geometry only: staff lines, column bands, text boxes. No ML.
- Automatic detection, human review later (Phase 3).
- Outputs: EPUB 3 (primary) and CBZ, grayscale PNG, 1400 px target width.
- JSON project file keeps the decisions, so re-export never re-detects.

## Reference material

- `~/music-library/born-digital.pdf` — born-digital, two-column pages,
  music in the Petrucci font. Phase 1 target.
- `~/music-library/scanned.pdf` — scanned,
  1624×2308 bilevel pages with a bad OCR layer. Phase 2 target.

Neither file is copied into this repository, and tests must not quote their text.

## Prerequisites

- Rust (stable), Node (for the Phase 3 frontend).
- Ghostscript and Tesseract are installed on the dev machine; Tesseract is
  missing the Spanish traineddata (`spa`), needed in Phase 2.

## Start here

Open a session in this directory and execute the Phase 1 plan task by task.
