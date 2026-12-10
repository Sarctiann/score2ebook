# Backlog

**This file is temporary and will be deleted.** Do not use it as memory and do
not let it grow. Take one item, finish it end to end — including any sub-task it
spawns — and delete the item from this file in the same change.

Items are ordered by how much they improve the result for the reader, not by
effort. Every item is a self-contained change: a failing test first, then the
code, then green, then a rebuild of the app.

Scope reminder: technical music-theory books where text and graphics compete for
density on every page. Notation never becomes text; anything hanging off a staff
travels inside the crop.

## 1. Merge, split and reclassify what detection produced

**Why.** The most common detection error is a boundary: two columns fused into
one text block, one system split in two, prose swallowed by a crop, a figure the
user has to redraw as text. Today the only recovery is **Re-detect**, which
discards every manual edit and the review state. There is no way to say "these
two are one" or "this is a caption, not a crop".

**Change.**

- Merge two adjacent items of the same kind (text blocks, regions) into one.
- Split one item at a pointer position or at a drawn line: two boxes from one.
- Reclassify: text block → figure, region → text block, figure → region. A
  reclassification carries the absorbed text with it, in both directions.
- Every operation is a normal project edit: marked unsaved, persisted in the
  `.S2E`, and export uses the result without re-detecting.

**Where.** `crates/core/src/project.rs` (operations on `Page`), `crates/ui/src/editor.rs`
(HTTP endpoints), `crates/ui/assets/app.js` (selection, inspector actions,
`Add figure` mode becomes a small toolbox).

**Done when.** A fused block can be split and both halves keep their text; two
regions can be merged and the crop re-renders from the union; a region can
become text and its pixels stop appearing in the EPUB; each operation survives a
save/reopen of the `.S2E`.

## 2. Undo/redo, and a guard before losing work

**Why.** Edits are cheap to make and expensive to lose: an accidental drag, a
deleted box or a wrongly resolved review page has no way back short of
re-detecting the book.

**Change.** An undo stack over project mutations (box move/resize, add/delete,
text edit, reclassify, flow reorder, review status), with redo, keyboard
bindings and a visible control. Ask before closing or navigating away from an
unsaved bare-PDF session, and offer to write the `.S2E` on exit.

**Where.** `crates/core/src/project.rs` (a command or snapshot model), `crates/ui/assets/app.js`
(history, keybindings), `crates/ui/src/editor.rs` (session save on close).

**Done when.** Undo/redo restores a box, a text edit, a reorder and a review
status; closing with unsaved changes prompts once and the prompt can save.

## 3. The review queue explains itself

**Why.** A flagged page says a decision is needed, not which one. Findings
already carry `kind` and a human `detail` (`crates/core/src/model.rs`), and the
editor does not surface them: the user opens the page and searches for the
problem.

**Change.** Show each finding's kind and detail on the review row and on the
page. Order the queue by severity. Add "resolve and jump to the next pending
page" to the keyboard, plus a filter by finding kind and a bulk resolve for one
kind. Keep the existing pending/visited/resolved states.

**Where.** `crates/ui/assets/app.js` (Review tab, split control, keybindings),
`crates/ui/src/editor.rs` (findings in the payload), `crates/core/src/review.rs`
(severity ordering).

**Done when.** Every row names its finding kind and detail; a page with three
findings shows all three; the keyboard pass resolves and advances; filtering by
kind and resolving the filtered set work and are persisted.

## 4. Flag illegible text: private-use glyphs and empty OCR

**Why.** `## Why` in the README says it plainly: a born-digital book draws
notation with a music font, so its text layer is private-use garbage. That
garbage is stripped from the output but is not a finding today, so a page can
ship with unreadable text and no review flag unless some other symptom happens
to fire.

**Change.** A new `FindingKind` for text that cannot be read: a block whose
characters are mostly private-use or unmapped, and a scanned page whose OCR
produced nothing (or nothing above a character-per-area floor). Report the
share, so the user knows how much is missing.

**Where.** `crates/core/src/model.rs` (the new kind), `crates/core/src/textflow.rs`
or `crates/core/src/review.rs` (the check), `crates/core/src/report.rs`.

**Done when.** The synthetic fixture with a private-use text block produces the
finding with the right share; a page with no OCR text produces it too; a normal
page does not.

## 5. Accessible figures and correct document metadata

**Why.** Images already carry `alt` from the caption, but the language in the
package is hardcoded (`<dc:language>es</dc:language>` in
`crates/core/src/epub.rs`) and nothing checks the package against the
accessibility rules.

**Change.** `dc:language` from the project, a `nav` with chapter titles (already
there: check it stays valid), and `alt` fallbacks where a figure has no caption.
No detection change.

**Where.** `crates/core/src/epub.rs`, `crates/core/src/chapters.rs`,
`crates/core/src/project.rs` (a language field).

**Done when.** epubcheck passes with the accessibility checks enabled, every
`img` in the output carries non-empty alt text, and the OPF declares the
project's language instead of a constant.

## Done

- **EPUB validation in the suite.** `the_epub_passes_epubcheck` in
  `crates/core/tests/epub.rs` runs epubcheck over the generated book when
  `EPUBCHECK` points at the jar or script (or a bare `epubcheck` is on `PATH`),
  and skips otherwise. The release workflow installs epubcheck 5.2.1 on the
  Linux job. Verified on macOS: the test fails with a wrong jar and passes with
  the real one.

## Later, not now

- Auto-proposing the box for possible figures instead of only flagging them.
- Per-page overrides of target width and crop dpi.
- Upscaling short systems that stop below the 1400 px target on 150 dpi scans.
