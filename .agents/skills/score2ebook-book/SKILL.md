---
name: score2ebook-book
description: Use when converting, reviewing or laying out a prose or technical PDF book with score2ebook, selecting --mode book, inspecting headings, figures, formulas, code listings and text repair, or splitting and handing a book to translation
---

# Score2ebook book mode

Load `score2ebook` first and follow its source-protection and session rules.
This skill covers prose and technical books: headings, prose, code listings,
figures, formulas and auditable text repair.

## Mode selection

- Use `--mode auto|music|book` on `convert`, `bundle`, `edit`, `api` and
  `split` with PDF input. `auto` is the default: it resolves to `book` when the
  probe finds no plausible staff pages, and to `music` when staves with
  notehead/barline or music-font evidence are found. Explicit `--mode book` or
  `--mode music` wins.
- `s2e api` keeps `--mode jsonl|repl` for transport; when combining a detection
  mode with interactive transport, pass `--mode book --transport jsonl`.
- The resolved concrete mode is stored in `settings.detection_mode` inside
  `project.json` and `GET /api/meta`. `PUT /api/settings` accepts the enum but
  does not rewrite pages; the next `POST /api/detect` uses it.
- `--mode` is not used with a `.S2E` bundle: the command fails with
  `--mode is not used with a .S2E bundle`. Never run re-detection on an existing
  bundle without explicit user confirmation.

## Three element groups

A detected book page separates its content into three groups:

1. **Text** — headings, prose, lists, notes, footnotes and `Code` listings.
   These are extracted, repaired where needed and translated.
2. **Legible regions** — `Formula` image crops for display and inline math.
   They stay images, keep their pixels, and never leak glyphs into prose. No
   LaTeX is generated; `math.latex` stays `null` unless a later editor attaches
   one. A lone operator in prose or a heading never makes a display formula,
   stacked fractions keep their numerator and equation number, and a formula
   inside a figure belongs to the figure image.
3. **Figures** — diagrams, photos and illustrations promoted from figure
   candidates into `Figure` regions, with labels absorbed and captions attached.

## Inspect the detected book

1. Read `GET /api/meta` and check `settings.detection_mode` is `book` (or the
   intended mode) before inspecting pages.
2. Read `GET /api/page/{n}` and check `page.kind`, `text`, `absorbed`, `regions`,
   `flow`, `findings` and `text_repair`.
3. Headings are `BlockKind::Heading` blocks; `Document.chapters` and slice
   `series.trailing_section` come from them, never from repeated running
   headers. Inspect each page's headings and chapter marks rather than assuming
   structure.
4. Figure regions may carry `caption`; the caption is a normal `Caption` block
   in `page.text`. Check that diagram labels moved to `absorbed`, that tables
   and code listings did not become figures, and that accepted figures cover
   their pixels. A generous image placement is trimmed before its caption so
   the caption and prose below it stay in `page.text`. Captions and code never
   count as text-panel evidence, and numbered code listings keep their line
   numbers inside the `Code` block.
5. Formula regions have `kind: "formula"` and `math: {display, latex: null}`;
   their words are in `absorbed`, not `page.text`.
6. `Code` blocks preserve line breaks and indentation and render as preformatted
   monospace text. Keep code verbatim; it is not translated and not repaired.
7. Structural edits in a book project keep the book ownership rules: figures
   and formulas own the text blocks whose centre falls inside them, captions,
   running headers and code stay text, and a kept formula keeps its absorbed
   glyphs. Removing one false region never releases another formula's glyphs.
   Replacing the region array (`PUT /api/page/{index}/regions`) can grow a
   clipped figure or formula rectangle so its labels are absorbed cleanly.
8. When `page.text_repair` is present, inspect each entry's `block`, `original`,
   `repaired` and `rules`. Repair never modifies the source PDF bytes; use the
   audit record (and `restore_original` through core/API workflows) instead of
   silently rewriting extraction.

## Workflow handoffs

- Splitting: hand a book project to `score2ebook-slices`. Page flags stay
  1-based; model, JSON and API page indices are zero-based. `detection_mode` is
  copied into every slice; a `.S2E` slice refuses `--mode`.
- Translation: hand one slice to `score2ebook-translate`. Headings and captions
  translate in place and update chapter marks and region captions; code blocks
  and formula regions are not translated.
- Merging: hand translated or untranslated slices to `score2ebook-merge` to
  restore one plain project.
- Re-detection changes the model and discards manual edits; ask the user before
  running it.

## Guardrails

- Never translate or mark `Code` blocks; the translation route rejects them with
  `block <id> is a code listing and is not translatable`.
- Never translate `Formula` regions, `absorbed` blocks or figure pixels, and
  never generate or machine-translate LaTeX.
- Never use `<<traducción>>` for real prose, headings or captions. The marker
  is only for text trapped inside images, such as diagram labels or captions
  inside figure pixels.
- Never modify the source PDF bytes or silently repair text without keeping the
  `PageTextRepair` audit record.
- Never re-detect an existing `.S2E` bundle without user confirmation; pass
  `--mode` only for PDF input.
- Never copy real textbook text into repository files, tests or fixtures; use
  synthetic fixtures or tiny public-domain snippets only.
- Do not invent page indices, block ids, region ids or flow references.
