# Series metadata and slice options

Every slice is a valid `.S2E` bundle whose `project.json` carries a `series`
object. The manifest remains `{"format":"score2ebook-project","version":1}` and
`PROJECT_VERSION` stays `1`; all new fields are optional defaults so old files
load with `series: null`.

## `series` schema

```json
{
  "id": "s2e-4f2a9c1d8b7e6a50",
  "index": 1,
  "total": 3,
  "parent_bundle": "book.S2E",
  "previous_bundle": null,
  "source": {
    "sha256": "4f2a9c1d8b7e6a50...",
    "byte_size": 1234567,
    "total_pages": 537
  },
  "first_page": 0,
  "last_page": 99,
  "overlap_previous": null,
  "overlap_next": {"first_page": 0, "last_page": 99},
  "trailing_section": {
    "page": 0,
    "title": "CAPITULO UNO",
    "incomplete": true
  },
  "language": "es",
  "created_at": 1798329600000,
  "updated_at": 1798329600000
}
```

- `id` is deterministic for a new series: `s2e-` plus the first 16 lowercase hex
  characters of the source PDF SHA-256. Continuing with `--previous` keeps it.
- `index` and `total` are 1-based slice ordinals. `total` is `null` for a
  limited `--count` run and `Some(n)` when the complete split was planned.
- `parent_bundle` is the input file name; `previous_bundle` is the immediately
  preceding slice file name when chained.
- `source.sha256`, `byte_size` and `total_pages` describe the physical source PDF
  (`total_pages` is the PDF page count, not the number of selected pages).
- Page indices are zero-based physical PDF indices everywhere in the model,
  `project.json` and HTTP/MCP JSON. CLI page flags and printed ranges are 1-based.
- `overlap_next` is set only when `trailing_section.incomplete` is true and is
  `{first_page: trailing_section.page, last_page: series.last_page}`.
  `overlap_previous` is the matching `overlap_next` of the previous slice.
- `language` is the content language (`settings.language`); a translated slice
  stores its target language here.

## Options and entry points

CLI:

```text
s2e split <INPUT> --out-dir <DIR> --pages-per-slice <N>
          [--start-page <PAGE>] [--previous <slice.S2E>]
          [--count <N>] [--pages <SPEC>]
          [--dpi <N>] [--target-width <N>] [--screen-height <N>]
          [--color-mode grayscale|srgb|kaleido3]
```

Live HTTP: `POST /api/split` with `out_dir`, `pages_per_slice`, and optional
`count`, `start_page` (zero-based) and `previous`. It returns `series_id`,
`slices` metadata and `warnings`, and does not mutate the live project.

MCP: `split_project` posts the same body to `POST /api/split` and returns the
same response.

`--pages` and render/detection flags apply only to PDF input; `--pages` on a
`.S2E` bundle fails with `--pages is not used with a .S2E bundle`.

## Copy and segment rules

- Pages are cloned only within `first_page <= page.index <= last_page`, sorted by
  physical `index`, never renumbered. Sparse `--pages` projects keep their
  available pages.
- Text, absorbed blocks, regions, systems, columns, flow, findings, review,
  skew, size, page kind and findings are copied verbatim. Settings and UI
  preferences are copied; translation metadata and page/block flags are copied
  when the source is translated.
- Chapters inside the range are kept; a first-page mark is added when the first
  page is a known section start. Cross-page flow is never created.
- `source.pdf` bytes are copied byte-for-byte into every slice; no rendering or
  re-detection happens during slicing.
- Splitting a bundle that already has `series` fails with `<path> is already a
  slice of series <id>; merge it into a plain project before splitting again`.
