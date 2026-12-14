# Text-review checks and evidence

## Severity guide

| Severity | Use when |
| --- | --- |
| `blocker` | A meaningful paragraph, section, caption, or note is missing; the output is materially misleading. |
| `major` | A paragraph is garbled, truncated, duplicated, or badly out of order; notation leaked into prose. |
| `minor` | A localized split, punctuation, or heading issue does not change meaning. |
| `note` | The source is ambiguous or the user must choose between defensible interpretations. |

## Evidence checklist

A useful finding includes:

- zero-based page index;
- source block ID or image region;
- output chapter/page and paragraph position;
- a short identifying fragment from each side;
- why the difference is a defect rather than a harmless reflow;
- proposed action and verification step.

## Common false positives

- A source paragraph split across two output paragraphs.
- A source paragraph merged with a neighboring paragraph of the same meaning.
- OCR punctuation differences that do not change meaning.
- A caption emitted near its image instead of beside the citing paragraph.
- A running header correctly removed from the output.

## Common missed defects

- A short final sentence dropped from an otherwise good paragraph.
- A one-word paragraph caused by a broken text box.
- A duplicated paragraph at a page boundary.
- A column emitted after the wrong column.
- A footnote emitted as ordinary body prose.
- A music-font private-use character silently removed from a sentence.

## Verification after a fix

1. Re-export the EPUB.
2. Re-run `epub_pages.py` for the affected pages.
3. Re-read the source and output paragraphs.
4. Mark the finding resolved only when the defect is gone and no new issue was
   introduced.
