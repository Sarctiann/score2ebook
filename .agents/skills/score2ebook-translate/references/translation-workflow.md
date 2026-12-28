# Translation workflow reference

## 1. Open and inspect

```bash
s2e api --source book-slice-01.S2E --mode jsonl
```

- Send presence for each page before reading or editing it.
- Read `GET /api/meta`: confirm `meta.series` is present (slice), note
  `pages`, `settings.language`, `meta.translation` and `meta.series.language`.
- Read pages in order with `GET /api/page/{n}`; `page` is zero-based. Inspect
  `text`, `absorbed`, `regions`, `flow`, `translation` and block ids.

## 2. Set translation metadata

```json
{"protocol":1,"id":"tr","method":"PUT","path":"/api/translation","body":{
  "source_language":"es",
  "target_language":"en",
  "source_bundle":"book-slice-01.S2E",
  "status":"in_progress"
}}
```

MCP: `update_translation` with the same fields. `PUT /api/translation`
requires `series` and rejects invalid BCP-47 tags or equal source/target. It
sets `Project.translation`, `settings.language` and `series.language`.

## 3. Translate existing text

For each page:

1. Mark it `in_progress`:

```json
{"protocol":1,"id":"p0-start","method":"PUT","path":"/api/page/0/translation","body":{"status":"in_progress"}}
```

2. Write the complete text array with `PUT /api/page/0/text`; the array length
   and order must match `page.text` exactly. This preserves block ids, rects,
   kinds, regions and flow and keeps translation flags on existing blocks.
   MCP: `update_text`.

3. Mark finished blocks and page status:

```json
{"protocol":1,"id":"p0-done","method":"PUT","path":"/api/page/0/translation","body":{"status":"translated","blocks":[1,2,4]}}
```

MCP: `update_page_translation`. Unknown or `absorbed` block ids are rejected
with `no text block <id> on this page`. Existing `added: true` flags are
preserved.

Translate coherently across the section context from `doc.chapters`/headings,
using neighboring blocks and pages, not isolated word substitution.

## 4. Add `<<traducción>>` blocks when needed

Only for text trapped inside an image (diagram labels, captions drawn in the
crop) that cannot be edited as normal text. Never change `absorbed` blocks or
region crops.

```json
{"protocol":1,"id":"add","method":"POST","path":"/api/page/0/edit","body":{
  "op":"add_translation",
  "rect":{"x0":40,"y0":300,"x1":320,"y1":360},
  "kind":"caption",
  "text":"<<traducción>> Text visible only in the figure",
  "language":"en",
  "after":{"kind":"region","region":3}
}}
```

MCP: `edit_page` with the same `edit` object. Rules:

- The text MUST start with the literal `<<traducción>>` marker followed by
  content; otherwise `translation block must start with <<traducción>>`.
- Kind must be `prose`, `caption`, `note` or `footnote` (no headings or running
  headers).
- Rect must be inside the page and outside every region rectangle; otherwise
  `translation block must be placed outside image regions`.
- `after` must name an existing text block or region; omit it to append at the
  end of the resolved flow.
- The block is stored in `page.text` with `translation.added: true` and the
  target language; export renders the literal marker XML-escaped.

## 5. Finish and verify

- After all pages, set translation metadata `status: "complete"` with
  `PUT /api/translation` or `update_translation`.
- `POST /api/save` (MCP `save`), then export with `POST /api/export` (MCP
  `export`) to a new file path.
- Verify in the exported EPUB/XHTML that the target language is declared, the
  marker is visible as `&lt;&lt;traducción&gt;&gt;` where added, and notation
  images and absorbed content are unchanged.
- Confirm `source.pdf` bytes and `series.id` still match the source slice so the
  translated slice can be merged with other translated slices.
