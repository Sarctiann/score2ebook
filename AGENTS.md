# Project rules — score2ebook

## Language

- Conversation with the user: Spanish, brief.
- Everything written to disk (code, comments, docs, commits): English.

## Read before changing anything

- `docs/superpowers/specs/2026-12-01-score2ebook-design.md` — the design.
- `docs/superpowers/plans/2026-12-01-score2ebook-phase1.md` — the current plan.

Execute the plan task by task. If a task's assumption turns out wrong, fix the
plan first, then the code.

## Design invariants (do not break without asking)

- Notation never becomes text. Anything hanging off a staff travels inside the
  image: chord symbols, lyrics, dynamics, fingerings, rehearsal marks, note names.
- Crops are per system, not per page and not per whole example block.
- Detection is deterministic geometry. No ML models, no OCR in Phase 1.
- The pipeline is page-classification driven: vector and scanned pages take
  different branches, decided per page.
- Coordinates are PDF points, origin top-left, y growing downward.
- Output images are 8-bit grayscale PNG, 1400 px target width.

## Engineering rules

- TDD: failing test first, then the implementation, then green, then commit.
- `cargo test --workspace` must pass at the end of every task.
- Keep `mupdf` types inside `crates/core/src/pdf.rs`. The rest of the codebase
  talks to our own model types.
- No network access at runtime.
- Never copy text from the user's books into the repository or into tests.
  Fixtures are synthetic PDFs built by the test helper.
- MuPDF is AGPL-3.0. Do not add it to anything meant for distribution; that
  would require the pdfium backend.
- Do not create git commits unless the user asks, except inside plan tasks
  where the step explicitly says to commit.

## Useful commands

```bash
cargo test --workspace
cargo run -p score2ebook-cli -- convert <pdf> --out /tmp/book.epub --format both
SCORE2EBOOK_CORPUS=~/music-library cargo test -p score2ebook-core --test corpus
```
