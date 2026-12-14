---
name: score2ebook-text-review
description: Use when comparing score2ebook output paragraphs with source pages to find missing, duplicated, garbled, reordered, incomplete, or incoherent text and notation that leaked into prose
---

# Score2ebook Text Review

Review conversion text page by page. Compare the source page model and, when
needed, the source image with the exported EPUB paragraphs. Record reproducible
findings; do not edit the project. Load `score2ebook` for the CLI/API contract.

## Inputs

- source PDF or `.S2E` bundle;
- `GET /api/page/{index}` JSON for each reviewed page;
- source page image when the text layer is uncertain;
- page-ordered EPUB JSON from `scripts/epub_pages.py`;
- active quality-review tracking files.

The extractor requires Python 3.10 or newer and uses only the standard library.
Load this skill's base directory and run it from there:

```bash
python3 scripts/epub_pages.py book.epub --output epub-pages.json
```

When the skill is installed globally, the script is at
`~/.config/opencode/skills/score2ebook-text-review/scripts/epub_pages.py`; when
it is installed in a project, it is under that project's
`.agents/skills/score2ebook-text-review/scripts/`.

Use `--pages 0-4,8` to limit the extraction to a batch.

## Per-page workflow

1. Read the source page's `text` blocks in their stored order.
2. Read the EPUB items for the same zero-based page index.
3. Compare meaning and order, not only exact strings. Detection may merge or
   split blocks, and OCR may differ from the source image.
4. Inspect the source image whenever the source text and output disagree or the
   page is scanned. Fetch the full page with `GET /pdf/{index}.png` and decode
   its base64 body; `/api/page/{index}/preview` is HTML, not the source image.
5. Check continuity with the previous and next page.
6. Record each distinct issue with evidence and severity.

## Checks

### Completeness

- every meaningful source paragraph appears in the output;
- no paragraph is truncated;
- no page is nearly empty despite substantial source content;
- captions, footnotes, and editorial notes are not lost.

### Coherence

- paragraphs read as complete thoughts;
- no isolated letters or unexplained fragments;
- no impossible punctuation or garbled OCR strings;
- headings and subheadings match the content they introduce.

### Order

- explanation precedes the score it describes;
- notes and extra details follow the main material;
- editor/author notes remain attached to the relevant passage;
- two-column prose finishes the first column before the second.

### Notation leakage

- chord symbols, lyrics, dynamics, fingerings, rehearsal marks, and note names
  stay inside images;
- short chord or interval labels just above a staff do not become isolated text;
- diagram labels from a circle, chart or schematic do not become prose;
- private-use glyphs or music-font garbage never appear as prose;
- a caption may remain text, but the notation it names stays in the image.

### Page furniture

- an isolated number in the top or bottom furniture band is a folio, not a
  footnote or paragraph;
- running headers and page numbers do not appear in the output text.

### Continuity

- a paragraph starting mid-sentence has a valid continuation from the prior
  page;
- a paragraph ending mid-sentence continues on the next page;
- repeated headers, page numbers, or running titles are not emitted as content.

Read `references/text-checks.md` for severity and evidence guidance.

## Finding shape

```json
{
  "id": "finding-0001",
  "page": 3,
  "kind": "text",
  "severity": "major",
  "summary": "The final sentence of the paragraph is missing.",
  "evidence": {
    "source_block": 7,
    "source_ending": "short identifying fragment",
    "output": "The EPUB paragraph ends before the source sentence."
  },
  "proposed_action": "Restore the missing sentence from the source page.",
  "status": "open"
}
```

Quote only the minimum source text needed to identify the problem. Never copy
long passages from the user's book into the tracking file.

## Guardrails

- Do not fix text during review.
- Do not assume the OCR text layer is ground truth on scanned pages.
- Do not flag a harmless block split as missing content.
- Do not report a page clean without reading both source and output.
- Do not convert notation into text to make comparison easier.
