---
name: score2ebook-slices
description: Use when slicing a music-theory PDF or .S2E project into tomos for parallel agent or session work, when splitting an existing project, or when continuing a progressive slice from its trailing section start page
---

# Score2ebook slices (tomos)

Load `score2ebook` first and follow its source-protection and session rules.
Use this skill for slicing a PDF or plain `.S2E` into progressive tomos, splitting
an existing project, or continuing a slice from a trailing section.

## Inputs

- `<INPUT>` is a PDF or a **plain** `.S2E` project without `series`.
- A slice already carrying `series` cannot be split again (never nest series):
  merge it into a plain project first with `score2ebook-merge`.
- A translated plain project can be split; its translation metadata and
  per-page/per-block flags are copied to every slice and `series.language` is
  the target language.
- A `.S2E` input uses its stored project decisions without re-detection. Do not
  pass `--pages` or `--mode` with a bundle; they are rejected (`--pages is not
  used with a .S2E bundle`, `--mode is not used with a .S2E bundle`). PDF input
  runs normal detection with optional `--mode auto|music|book` and render flags.

## Split commands

```bash
s2e split book.pdf --out-dir slices --pages-per-slice 100
s2e split book.S2E --out-dir slices --pages-per-slice 100 --count 1
s2e split book.S2E --out-dir slices --pages-per-slice 100 \
  --previous slices/book-slice-01.S2E
```

- `--pages-per-slice <N>` is the target page budget.
- `--out-dir <DIR>` receives `<stem>-slice-NN.S2E` files (two-digit index). The
  input is never overwritten; existing slice files are replaced atomically.
- `--count <N>` stops after N slices; `series.total` is `null` when the run is
  limited and only known when the split reaches the end.
- `--start-page <PAGE>` is 1-based physical; the default is 1. Add 1 to
  zero-based page indices to page flags (for example `last_page = 2` is CLI page
  `3`). `--start-page` cannot be combined with `--previous`.
- `--previous <slice.S2E>` continues a series: index increments, the start comes
  from the previous slice's `overlap_next` (or `last_page + 1`), and
  `previous_bundle` is recorded. Its source PDF SHA-256 and series id must match
  the input.
- Live and MCP equivalents: `POST /api/split` and the `split_project` tool.
- A one-slice split still writes a series slice (`index: 1`, `total: 1`).

## Progressive overlap rule

Inspect each written slice's `series` metadata immediately, especially
`series.trailing_section` and `series.overlap_next`.

- When `trailing_section.incomplete` is `true`, the slice ended inside a section.
  The next slice MUST begin at `trailing_section.page` (zero-based), using
  `--previous` or the equivalent 1-based `--start-page <trailing_section.page + 1>`.
  Never start after that page or the section will be split across tomos.
- The next slice starts with `overlap_previous` matching the previous
  `overlap_next`, repeats those pages by design and delivers the section whole.
  A completion slice may exceed the target budget once; the budget is a target,
  not a hard cap on completion.
- With `--count 1`, hand the next agent the previous slice path and the recorded
  trailing start; it continues with `--previous`.
- Each agent or session works on exactly one slice. Do not edit overlap copies
  differently unless you plan to resolve the conflict at merge time with
  `--on-conflict first` or `--on-conflict last`.
- In a book project, `doc.chapters` and `series.trailing_section.title` come
  from real `BlockKind::Heading` blocks on the page (multiple headings joined
  with ` — `); repeated top lines are `RunningHeader` and never section starts.
  Verify trailing titles against the recorded zero-based trailing page (CLI
  page flag is `page + 1`), and note that `detection_mode` is copied into every
  slice's settings.

## Handoffs

- Translation: hand a slice to `score2ebook-translate`; it produces a sibling
  translated `.S2E` with the same `series.id` and PDF hash.
- Merge: hand all slices to `score2ebook-merge` to restore one plain project.

## Guardrails

- Never overwrite or delete the source PDF or plain bundle.
- Never slice a slice; never split a whole book into one giant session when
  tomos are requested.
- Do not re-run detection on a `.S2E`; do not pass `--pages` with a bundle.
- Do not ignore an incomplete trailing section or skip `--previous` continuation.
- Do not edit `series` records by hand; let the splitter and translation API
  maintain them.
- Verify that every output opens, keeps the same PDF bytes and has the expected
  `series` metadata before handing it on.

## Checklist

1. Confirm the input is a PDF or plain project.
2. Split with the intended budget, count and start/previous options.
3. Read back `series.index`, `total`, ranges, `trailing_section` and
   `overlap_next`.
4. Continue from the trailing page when incomplete.
5. Hand each slice to translation or merge and report paths to the user.
