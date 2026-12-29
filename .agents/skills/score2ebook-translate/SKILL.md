---
name: score2ebook-translate
description: Use when translating a score2ebook slice into another language, producing a translated .S2E with coherent text across paragraphs and sections, image content untouched, and <<traducción>> blocks for text trapped in images
---

# Score2ebook translate

Load `score2ebook` first. Translate one slice at a time into a sibling `.S2E`;
the source slice stays untouched. Never translate a whole book in one session
when it was split into slices.

## Preconditions and setup

- Require `series` metadata in the bundle (a slice). A plain project must be
  split first with `score2ebook-slices`.
- Work on a copy and open one live session, for example
  `s2e api --source book-slice-01.S2E --mode jsonl`.
- Announce the source and target BCP-47 languages to the user before editing.
- Set project translation metadata with `PUT /api/translation` (or MCP
  `update_translation`), for example:
  `{"source_language":"es","target_language":"en","source_bundle":"book-slice-01.S2E","status":"in_progress"}`.
  This sets `series.language` and `settings.language` to the target.
- Read section context first: `doc.chapters`/heading blocks and the page list in
  order (`get_meta` and `GET /api/page/{n}`).

## Translate coherently

- Group pages by section and translate with context across paragraphs and page
  boundaries in the same section; preserve headings, lists, notes, footnotes,
  captions and reading flow.
- For an existing page, write the complete text array in one request with
  `PUT /api/page/{n}/text` (or MCP `update_text`): same length, order, block ids,
  geometry, kinds, regions and flow. Do not send block objects.
- Never edit `absorbed` blocks, region pixels, notation, chord symbols, lyrics,
  dynamics or other text inside images. Score crops stay untouched images.
- Mark finished pages with `PUT /api/page/{n}/translation` (or MCP
  `update_page_translation`) using `status: "translated"` and the block ids you
  translated; `update_text` alone does not set block flags. Mark the page
  `in_progress` while working.
- When all pages are done, set translation metadata `status: "complete"`.

## Book mode translation rules

- `BlockKind::Heading` blocks translate in place and stay `Heading`: keep their
  numbering (for example `1.7.4 Archivos`) and never rewrite a heading as
  `<<traducción>>` text. Changing heading text updates matching chapter marks
  and exported EPUB nav titles.
- `Caption` blocks translate in place as captions; the matching
  `Region.caption` is synchronised for alt text. Do not prefix real headings,
  captions or prose with `<<traducción>>`.
- `BlockKind::Code` blocks are never translated: skip them when writing the text
  array and when marking translated ids. `PUT /api/page/{n}/translation`
  rejects a code id with `block <id> is a code listing and is not translatable`.
  Keep the source listing verbatim.
- `RegionKind::Formula` regions and their `absorbed` words are never
  translated; render them as the existing image crops and never generate or
  translate `math.latex`. Translate the surrounding prose fragments with the
  whole sentence as context.
- Keep the project's `settings.detection_mode` (`music` or `book`) unchanged in
  translated slices and merged projects.

## Added `<<traducción>>` blocks

Add a block only for meritorious image-trapped text, diagram labels or figure
captions that exist only inside an image (`images`/crop pixels cannot be
translated). Real prose, `Heading` and `Caption` blocks and formulas are normal
page content or images and must not use the marker:

- Use the `POST /api/page/{n}/edit` operation `add_translation` (or MCP
  `edit_page` with that edit object). Choose kind `prose`, `caption`, `note` or
  `footnote`; headings/running headers are rejected.
- The text MUST start with the literal marker `<<traducción>> ` (lowercase
  Spanish marker with `ó`, independent of target language).
- Place the rect inside the page and outside every region/crop rectangle; use
  `after` to insert the block immediately after the related text or region in
  flow, or omit it to append at the end.
- Language must match the project's target language; the block gets
  `translation.added: true` and an optional `source_block`.

## Save, verify and export

- Save the bundle (`POST /api/save`) and export to a sibling path such as
  `book-slice-01.en.epub`; verify `<dc:language>`/`xml:lang` and exported text.
- Confirm `series.id` and `source.pdf` hash are unchanged, `series.language`
  equals the target, every page is marked translated and added blocks carry the
  literal marker.

## Guardrails

- Never edit the source slice or overwrite its PDF.
- Never translate notation, staff-attached text, `absorbed` blocks or image
  pixels.
- Do not strip the `<<traducción>>` marker in preview or export; do not
  localize it.
- Do not alter block geometry, ids, kinds or regions while replacing text; do
  not create headings for chapter marks.
- Do not dispatch subagents without the user's permission.
- Verify every write response and save explicitly.

See `references/translation-workflow.md` for the full request sequence.
