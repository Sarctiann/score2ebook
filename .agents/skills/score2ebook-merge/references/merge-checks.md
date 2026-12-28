# Merge checks reference

## Input identity check

For every slice bundle (`project.json` -> `series`):

- `series.id` values are identical.
- `series.language` and `settings.language` are identical.
- `series.source.sha256` equals the SHA-256 of the slice's `source.pdf` bytes;
  all slices carry the same source PDF hash, byte size and `total_pages`.
- Translation state matches: all slices have `translation` null or all have
  matching `source_language`/`target_language`.
- Slice indexes are unique and ranges overlap or touch with no gaps.

Quick check without trusting extensions alone:

```bash
s2e api --source slice-01.S2E --method GET --path /api/meta
```

`meta.series` shows the series id, language, source SHA-256 and page ranges.
The `merge_slices` core function repeats all checks; upstream errors are plain
text and must be reported unchanged.

## Overlap dedup and conflict policy

- Pages are collected by zero-based `Page.index` in ascending order.
- Identical overlapping pages are kept once with no warning.
- Divergent copies fail by default:
  `overlapping page <index> differs between slice <a> and slice <b>; pass --on-conflict first or --on-conflict last to choose`.
- `--on-conflict first` keeps the lower-index slice copy and warns
  `warning: overlap conflict on page <index>: keeping slice <a> copy`.
- `--on-conflict last` keeps the higher-index slice copy with the matching
  warning.
- Chapter marks on the same page with different titles follow the same policy
  and emit `warning: chapter mark conflict on page <index>: keeping slice <a> copy`.

## Source PDF mismatch

- Every slice's source PDF bytes are hashed with SHA-256. Any difference emits
  `warning: source PDF differs between <first-name> (sha256 <first>) and <other-name> (sha256 <other>)`.
- Without `--force` the merge fails after the warning with
  `source PDF mismatch; pass --force to merge with the first slice PDF`; no
  output is written.
- With `--force` the warning is kept, the first slice's PDF bytes are used, and
  the page range is still checked against `series.source.total_pages`.
- `--force` never relaxes series, language, translation, overlap or gap checks.

## Result check

- The output bundle's project has `series: null` and `version: 1`.
- Pages are ascending with overlaps deduplicated and match the slices'
  text/regions/flow/findings/review/translation state.
- `settings` and `ui` come from the first ordered slice; differing later slices
  produce warnings.
- Translated slices produce a plain translated project with the common target
  language; untranslated slices produce `translation: null`.
- Open or export the merged `.S2E` to confirm it is a normal project; it can be
  split again into a new series when needed.
