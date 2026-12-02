# TODO

Live backlog. Not a history: no dates, no "done" entries, no changelog.
When every item in a section is complete, delete the section.
Specifications belong in `docs/superpowers/specs/`; this file only says what is
still missing and where it is specified.

## Conversion performance

- [ ] Render pages at the largest scale the page's crops need instead of a flat
      300 dpi, if conversions still feel slow. Do not touch PNG compression: it
      is 0.5 s of the total and it is an output invariant.
      Measured on a 537-page born-digital book (release): detect 12 s,
      `render_all` 15 s, EPUB assembly 0.5 s. A debug build is ~20× slower, so
      the README insists on `--release`.

## Chapter titles

- [ ] Use the PDF outline when a book has one; neither target book does, so the
      path is unimplemented and untested.
- [ ] Extract the italic subtitle when it is typeset separately: the nav says
      `CAPÍTULO CUATRO`, not `CAPÍTULO CUATRO — Cómo practicar las escalas`.
      Some chapters already carry it (`CAPÍTULO UNO Teoría básica`).
- [ ] Chapter 12 is a scanned page, so it gets no mark until Phase 2.
- [ ] Cosmetic: the cover title loses the space (`TEORÍADEL JAZZ`) and the
      glossary title keeps its leading `&`. Both come from the letter-spacing
      rebuild and the page furniture; clean them in `chapters::collect`.

## Quality checks on the converted book

- [ ] 183 pages produce no regions. Verify none of them is a music page that
      detection missed; the report only flags pages that had systems.
- [ ] Check that front matter, index and title pages still emit their text.
- [ ] 98 regions still raise `region_overlaps_text` on the real book. Sample
      them: if they are notation labels the crop keeps duplicating text; if they
      are prose, the crop is cutting a line.
- [ ] Eyeball a sample of crops per chapter: narrow staves (found only by the
      fragment pass) are now included, so the crop count went up; confirm the
      extra ones are music and not table rows.
- [ ] Read three chapters on the Bigme and note failures (manual acceptance).

`s2e preview --pages ...` shows the PDF page and its EPUB content side by side;
use it for the checks above instead of loading the EPUB on the device.

## Phase 2 — scanned books

- [ ] Install Tesseract `spa` traineddata.
- [ ] Write `docs/superpowers/plans/YYYY-MM-DD-score2ebook-phase2-scans.md`.
- [ ] OCR module with Tesseract `spa`, page-kind branch in the pipeline, margin
      masking for spiral holes, real deskew before staff detection.
- [ ] Acceptance against a scanned book.

## Phase 3 — review UI and Tauri

- [ ] Write the Phase 3 plan.
- [ ] `crates/ui`: axum server plus the page viewer and box editor.
- [ ] Exposed parameters and presets (crop width, render dpi, merge budget,
      PNG compression) with specs in the design doc.
- [ ] Tauri wrapper and `.app` packaging.

## CLI gaps

- [ ] `--reuse` has no test: converting twice from a saved project must not
      re-detect and must produce the same EPUB.
