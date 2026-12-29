# Book mode model reference

Book mode is an additive layer over the existing `.S2E` project format.
`PROJECT_VERSION` stays `1` and `manifest.json` stays
`{"format":"score2ebook-project","version":1}`. Every new persisted field uses
`#[serde(default)]`, so old projects and bundles load with
`detection_mode: "auto"`, `math: null` and `text_repair: null`, and no `code`
blocks or `formula` regions. Page indices in the model, JSON and API are
zero-based physical PDF indices; CLI page flags are 1-based.

## Schema

### `DetectionMode` and `Settings.detection_mode`

```json
{"detection_mode": "auto"}
```

`DetectionMode` values: `auto` (default), `music`, `book`. `auto` is never the
result of a detection run: resolving `auto` stores the concrete `music` or
`book` value in `settings.detection_mode`.

### `BlockKind::Code`

`BlockKind` serializes as snake_case; `Code` serializes as `"code"`. A code
block is one `TextBlock` whose `text` keeps `\n` line separators and
indentation, whose `rect` is the union of its lines, and which is never
translated, repaired, or used for heading/caption/formula/figure detection. It
renders as `<pre><code>` in EPUB and preview.

### `RegionKind::Formula` and `MathInfo`

`RegionKind` values: `score`, `figure`, `formula`. A formula region carries:

```json
{
  "kind": "formula",
  "math": {"display": true, "latex": null}
}
```

`MathInfo` has defaulted fields `display` (true for a display equation, false
for an inline expression) and `latex` (reserved for an optional later
agent/translator-supplied string; this implementation always leaves it `null`).
Formula pixels stay in the normal region crop path; extracted formula words live
in `page.absorbed`, never in `page.text`, and are never translated. Figures keep
`math: null`.

### `PageTextRepair`

`Page.text_repair` is optional and defaults to `null`:

```json
{
  "version": 1,
  "blocks": [
    {
      "block": 3,
      "original": "Shared libraries.Near the middle",
      "repaired": "Shared libraries. Near the middle",
      "rules": ["missing_space"]
    }
  ]
}
```

`RepairedText` records `block` (the `TextBlock.id` in `page.text`), `original`,
`repaired` and `rules`. `TextRepairRule` values are `missing_space` and
`ligature`. Only changed blocks are listed; clean blocks are omitted, rerunning
repair is idempotent, and the source PDF bytes are never modified. Repair only
touches prose-like blocks (`Prose`, `Heading`, `Subheading`, `ListItem`, `Note`,
`Footnote`, `Caption`) and never `Code`, `absorbed` words, formula words or
`RunningHeader`.

## Detector run/skip table

| Stage | `music` mode | `book` mode |
| --- | --- | --- |
| Page `vector`/`scanned` classification, raster, OCR, drop-cap repair | runs | runs |
| Column detection | runs | runs |
| Staff detection, system grouping, short-system merge, gutter merge | runs | skipped |
| `mark_side_notes`, score region construction and absorption | runs | skipped |
| Heading/subheading classification | existing music rules | book style and number/chapter rules |
| `Code` block classification | not produced | runs |
| Text-layer repair | skipped | runs on prose-like text blocks |
| Vector figure candidates | `PossibleFigure` finding | guarded `Figure` region, rejected candidates stay findings |
| Scanned figure detection | current score-aware path | book guards for code, tables and panels |
| Formula detection | skipped | vector/text pages only |
| Captions, absorption and reading order | score rules | formula/figure rules |
| Page furniture / running headers | runs | runs |
| Chapter marks | existing music rules | `Heading` blocks, plus matching outline entries only |
| Score-specific findings (`NotationOutsideRegion`, score `RegionAspectOutlier`, `ZeroRegions`) | existing set | not emitted |

The existing first-page cover rule applies in both modes. In book mode the cover
does not feed captions or headings.

## CLI and API examples

```bash
s2e convert book.pdf --out book.epub --mode book
s2e bundle book.pdf --out book.S2E --mode book
s2e api --source book.pdf --mode book --transport jsonl
s2e split book.pdf --out-dir slices --pages-per-slice 60 --mode book
```

`--mode auto|music|book` works on `convert`, `bundle`, `edit`, `api` and
`split` for PDF input. A `.S2E` input rejects it with
`--mode is not used with a .S2E bundle`. Omitting `--mode` keeps the stored
setting, whose effective default is `auto`.

```json
{"protocol":1,"id":"meta","method":"GET","path":"/api/meta"}
```

`GET /api/meta` exposes `settings.detection_mode`. `PUT /api/settings` accepts
the enum (`400` on an unknown value) and leaves existing pages unchanged until
`POST /api/detect`; detection with `auto` stores the resolved concrete mode.
`GET /api/page/{n}` includes page `text_repair` and region `math`.

`PUT /api/page/{n}/translation` rejects a code block id with
`block <id> is a code listing and is not translatable`. Headings translated via
`PUT /api/page/{n}/text` stay `Heading` and update matching chapter marks;
translated captions update `Region.caption`. `<<traducción>>` blocks remain only
for text trapped inside images.

Example page inspection:

```json
{"protocol":1,"id":"page","method":"GET","path":"/api/page/57"}
```

Check `regions` for `figure`/`formula` kinds and `math`, `text` for `Heading`,
`Code` and `Caption` blocks, `absorbed` for figure labels and formula words, and
`text_repair` for repaired blocks with their original text.

## Real-book acceptance checks

Run these against the local source PDF only; never copy real book text into the
repository or tests:

- a known diagram page produces exactly one `Figure` covering the diagram and
  labels, labels in `absorbed`, caption attached as `region.caption` and kept as
  a `Caption` block, surrounding prose intact and no `Score` region;
- code-listing and ruled-table pages produce zero `Figure` and zero `Score`
  regions;
- previously reported `possible_figure` findings are either accepted `Figure`
  regions or explicit remaining findings with rejection reasons;
- `s2e split` with the book budget keeps `series.trailing_section.title`
  matching `Heading` blocks on the recorded trailing page, with valid coverage
  and overlap ranges;
- a page with missing spaces or ligature damage shows `text_repair` entries
  with `original`, `repaired` and `rules`; rerunning detection is idempotent and
  the bundled source PDF bytes are unchanged;
- translated slices keep headings as headings, sync chapter marks and captions,
  leave code `<pre>` untranslated, leave formulas as images without generated
  LaTeX, and use `<<traducción>>` only for image-trapped text.
