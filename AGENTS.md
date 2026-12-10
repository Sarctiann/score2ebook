# Project rules — score2ebook

## Language

- Conversation with the user: Spanish, brief.
- Everything written to disk (code, comments, docs, commits): English.

## Read before changing anything

- `docs/superpowers/specs/2026-12-01-score2ebook-design.md` — the design.
- `docs/superpowers/plans/2026-12-01-score2ebook-phase1.md` — Phase 1 (done;
  kept for its decisions and its "Spec divergences" section).

Execute the plan task by task. If a task's assumption turns out wrong, fix the
plan first, then the code.

## Design invariants (do not break without asking)

- Notation never becomes text. Anything hanging off a staff travels inside the
  image: chord symbols, lyrics, dynamics, fingerings, rehearsal marks, note names.
- Crops are per system, not per page and not per whole example block.
- Detection is deterministic geometry. No ML models, no OCR in Phase 1.
- Detection must generalise across books. Prefer structural, document-relative
  signals (geometry, relative type sizes, reading order) over conventions of the
  two target books (running headers, fixed page numbers, hardcoded titles). A
  rule that only works because these books happen to do it is a tuning knob,
  not detection.
- The pipeline is page-classification driven: vector and scanned pages take
  different branches, decided per page.
- Coordinates are PDF points, origin top-left, y growing downward.
- Output images are 8-bit PNG, grayscale by default, 1400 px target width.
  Colour output is opt-in (`srgb` or `kaleido3`) and never changes detection.

## Documentation

- `docs/TODO.md` is a temporary backlog, deleted when it empties. Never treat it
  as memory or grow it: take one item, finish it end to end (sub-tasks
  included), and delete the item in the same change.
- Specifications belong in `docs/superpowers/specs/`. Anything describing how a
  component behaves, its invariants or its interfaces goes there.
- Plans belong in `docs/superpowers/plans/`.

## Engineering rules

- TDD: failing test first, then the implementation, then green, then commit.
- `cargo test --workspace` must pass at the end of every task.
- Always rebuild the app after finishing a change or a fix
  (`bunx tauri build --config src-tauri/tauri.release.conf.json`) so the next
  manual test always runs the latest version, not a stale bundle.
- Keep `mupdf` types inside `crates/core/src/pdf.rs`. The rest of the codebase
  talks to our own model types.
- No network access at runtime.
- Never copy text from the user's books into the repository or into tests.
  Fixtures are synthetic PDFs built by the test helper.
- MuPDF is AGPL-3.0 and the workspace is AGPL-3.0-only. Distribute source and
  binaries together (GitHub Releases); never a non-AGPL or app-store build.
  A non-AGPL build would require porting `pdf.rs` to pdfium.
- Do not create git commits unless the user asks, except inside plan tasks
  where the step explicitly says to commit.
- When Chrome is driven through Playwright for a check, close the browser as
  soon as the check ends; never leave it (or its tabs) running.

## Releasing

- A release is `cargo run -p xtask -- release [patch|minor|major|--version X]`:
  it syncs the version files, commits `chore(release): vX`, tags `vX` and
  pushes branch and tag together. CI builds every platform, runs the tests and
  publishes the GitHub release with the generated changelog.
- **A broken build is repaired in place, not with a patch.** If a matrix job
  fails on a code or test issue, fix it on `main` with a normal commit, move
  the same tag to the fix (`git tag -f -a vX <fix-commit>`), push branch and
  tag (`git push --force origin main refs/tags/vX`) and let the tag push run
  the workflow; re-run it by hand with `gh workflow run release.yml --ref vX`
  if needed. The existing release is updated with the rebuilt assets and the
  notes now include the fix. Do not publish `X.Y.Z+1` for a build that never
  produced complete artefacts: that is a junk version.
- Only re-tag while the broken release is fresh (hours, not days) and nobody
  could depend on it. Once a release has complete artefacts, a fix is a new
  version.

## Useful commands

```bash
cargo test --workspace
cargo run --release -p s2e -- convert <pdf> --out book.epub --format both
cargo run --release -p s2e -- preview <pdf> --pages 100-125
SCORE2EBOOK_CORPUS=/path/to/book.pdf cargo test -p score2ebook-core --test corpus
```
