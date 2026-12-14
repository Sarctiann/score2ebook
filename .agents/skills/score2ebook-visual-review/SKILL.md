---
name: score2ebook-visual-review
description: Use when reviewing score2ebook pages for missing figures, incorrect figure-versus-text choices, tilted or clipped crops, unnecessary captured content, and wrong reading order around scores and editorial notes
---

# Score2ebook Visual Review

Review what the conversion captured as images and how those images sit in the
reading flow. Compare the source page, detected regions, exported crops, and EPUB
output. Record evidence and proposed corrections; do not mutate the project. Load
`score2ebook` for the CLI/API contract.

## Inputs

- source page image from `GET /pdf/{index}.png`;
- page JSON from `GET /api/page/{index}`;
- crop images from `GET /api/page/{index}/regions/{id}.png`;
- EPUB page extraction from `score2ebook-text-review`;
- active quality-review tracking files.

Load `score2ebook-text-review` and use the extractor bundled in that skill. The
script does not live in this visual-review directory.

## Per-page workflow

1. Read the source page as a whole before inspecting detected boxes.
2. Identify the teaching sequence: explanation, score, extra details, then
   editor/author notes.
3. List expected images: score systems, figures, diagrams, photos, and notation
   that must remain pixels.
4. Compare that list with `regions`, exported crops, and EPUB images.
5. Inspect every crop for tilt, clipping, unrelated content, and missing labels.
6. Verify the output flow preserves the teaching sequence.
7. Record each distinct issue with coordinates, IDs, and image evidence.

## Figure-versus-text decision

Capture content as a figure when:

- layout carries meaning that plain text would destroy;
- the content is a diagram, chart, screenshot, or visual example;
- labels and shapes must stay spatially related;
- extracting text would duplicate or fragment the same information.

Keep content as text when:

- it is ordinary prose, a caption, a footnote, or an editorial note;
- the reading order is linear and no spatial relationship matters;
- text remains searchable and accessible without losing meaning.

When the choice is ambiguous, record a `note` and ask the user. Do not decide by
convenience.

## Figure checks on scanned pages

- a large photo is a figure, even when no staff is nearby;
- a diagram whose layout carries meaning is a figure, and its short labels stay
  inside the image;
- shaded advice panels, practice lists, tables and prose boxes remain text;
- a page with no score regions is not automatically missing a figure; inspect
  the source image.

## Crop checks

For each region:

- all staff-attached content is inside the crop;
- chord symbols and interval labels just above the staff are included;
- lyrics, dynamics, fingerings, rehearsal marks, and note names are not cut;
- captions may stay outside, but the caption and image must remain associated;
- unrelated prose or neighboring systems are not captured;
- narrow prose fragments with spaces or sentence punctuation are not swallowed
  just because they sit near the staff;
- the crop uses PDF-point coordinates with a top-left origin;
- the region is not degenerate or outside the page.

## Rotation checks

Compare the source image, `systems[].angle_deg`, `regions[].angle_deg`, and the
exported crop. Flag visible slant even when metadata says zero. A proposed fix
must identify the region and the intended correction; do not rotate the whole
page to fix one local figure.

## Reading-order checks

Verify:

1. explanation;
2. score or figure that illustrates it;
3. extra details and examples;
4. editor/author notes.

Use the teaching intent when the source layout is ambiguous. A note that
explains the score should follow it; a note that introduces the example may
precede it. Record the reasoning in the finding.

Read `references/visual-checks.md` for severity and proposed-edit examples.

## Finding shape

```json
{
  "id": "finding-0002",
  "page": 5,
  "kind": "crop",
  "severity": "major",
  "summary": "The score crop cuts the right-hand chord symbol.",
  "evidence": {
    "region_id": 12,
    "rect": [40.0, 220.0, 410.0, 300.0],
    "source": "The chord label extends beyond x=410.",
    "output_image": "review-evidence/page-5-region-12.png"
  },
  "proposed_action": "Extend the region to x=432 and re-export.",
  "status": "open"
}
```

## Guardrails

- Do not crop away content just to make a cleaner image.
- Do not turn notation into text.
- Do not treat every detection finding as a confirmed visual defect.
- Do not propose a region edit without the current region ID and geometry.
- Do not apply broad layout changes when the evidence covers one region.
