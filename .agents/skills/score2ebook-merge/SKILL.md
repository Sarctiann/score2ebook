---
name: score2ebook-merge
description: Use when merging score2ebook slices ("tomos") back into one .S2E project, including verifying series identity and source PDF hashes, resolving overlap conflicts, and checking translation consistency
---

# Score2ebook merge (tomos)

Load `score2ebook` first. Use this skill to merge `score2ebook` slices
("tomos") back into one plain `.S2E` project, verifying series identity and
source PDF hashes, resolving overlap conflicts and checking translation
consistency.

## Preconditions

- Every input must be a slice bundle with `series` metadata; plain projects are
  rejected. Inputs may be given in any order and are sorted by `(index,
  first_page)`.
- All slices must share the same `series.id`, the same content language, and the
  same translation state. Mixing translated and untranslated slices fails, as
  do different source or target languages.
- Consecutive slices must touch or overlap; gaps and duplicate slice indexes
  fail.

## Merge command

```bash
s2e merge slices/book-slice-*.S2E --out book.merged.S2E
s2e merge slice-01.S2E slice-02.S2E --out book.S2E \
  --on-conflict first
```

- `--out` must end in `.s2e` and the result is a plain project (`series: null`).
- Identical overlapping pages are deduplicated silently. Divergent copies fail
  by default with the page and both slice numbers; choose `--on-conflict first`
  (lower slice index) or `--on-conflict last` (higher slice index) only after
  inspecting the page.
- Source PDF SHA-256 is checked across every input. If any differs, a warning is
  printed and the merge fails with `source PDF mismatch; pass --force to merge
  with the first slice PDF`. Never silently force: get explicit user approval
  before using `--force`, which keeps the first slice's PDF bytes.
- Warnings go to stderr; stdout prints `merged <n> slices into <out> (<pages>
  pages)`.
- Live and MCP equivalents: `POST /api/merge` and the `merge_projects` tool.

## Merging translated slices

Translated slices keep their page/block translation flags and merge into a plain
translated project with `settings.language` set to the common target language.
Overlap pages must still be identical or resolved with `--on-conflict`; do not
merge translated and untranslated tomos.

## Handling overlap conflicts

1. Run the merge; on a conflict read the page from each slice (for example with
   `s2e api --source slice-01.S2E --method GET --path /api/page/<zero-based>` or
   the MCP `get_page` tool).
2. Decide whether the difference is a legitimate edit to keep (fix the other
   slice copy or use the explicit conflict policy) or an accidental divergence.
3. Re-run with `--on-conflict first` or `--on-conflict last` (or MCP
   `on_conflict`) only for the chosen pages and report every warning.

## Guardrails

- Never force a source PDF mismatch without explicit user approval, and never
  ignore its warning.
- Never merge different series, languages or translated/untranslated tomos.
- Never overwrite or delete the source slices; write to a new output path.
- Never hand-edit `series` or hash metadata to bypass checks.
- Always confirm the result is a plain project that opens, and verify page count,
  overlaps and warnings before export.

## Checklist

1. Check `series.id`, source `sha256`, language and translation state of every
   input (see `references/merge-checks.md`).
2. Order inputs and confirm coverage/overlaps.
3. Run `s2e merge` or `merge_projects`.
4. Resolve divergent overlap pages deliberately with `--on-conflict`.
5. Inspect warnings, verify `series` is absent and open/export the result.
