# TODO

Live backlog. Not a history: no dates, no "done" entries, no changelog.
When every item in a section is complete, delete the section.
Specifications belong in `docs/superpowers/specs/`; this file only says what is
still missing and where it is specified.

## Conversion performance

- [ ] Render pages at the largest scale the page's crops need instead of a flat
      300 dpi, if conversions still feel slow. Do not touch PNG compression: it
      is 0.5 s of the total and it is an output invariant.
      Measured on the 537-page born-digital book (release, current code):
      54 s total, including OCR on its 21 scanned pages. A debug build is ~20×
      slower, so the README insists on `--release`.

## Chapter titles

- [ ] Use the PDF outline when a book has one; neither target book does, so the
      path is unimplemented and untested.
- [ ] Extract the italic subtitle when it is typeset separately: the nav says
      `CAPÍTULO CUATRO`, not `CAPÍTULO CUATRO — Cómo practicar las escalas`.
      Some chapters already carry it (`CAPÍTULO UNO Teoría básica`).
- [ ] Chapter 12 (printed pages 259–260) is scanned and its OCR heading does
      not reach the nav; the full conversion skips from CAPÍTULO ONCE to
      CAPÍTULO TRECE. Check the scan's text and heading on those pages.
- [ ] Cosmetic: the cover title loses the space (`TEORÍADEL JAZZ`) and the
      glossary title keeps its leading `&`. Both come from the letter-spacing
      rebuild and the page furniture; clean them in `chapters::collect`.

## Quality checks on the converted book

- [ ] 181 pages produce no regions. Verify none of them is a music page that
      detection missed; the report only flags pages that had systems.
- [ ] Check that front matter, index and title pages still emit their text.
- [ ] 98 regions still raise `region_overlaps_text` on the real book, plus one
      `region_aspect_outlier`. Sample them: if they are notation labels the crop
      keeps duplicating text; if they are prose, the crop is cutting a line.
      The 21 scanned pages now process, so no page is flagged `ScannedSkipped`.
- [ ] Eyeball a sample of crops per chapter: narrow staves (found only by the
      fragment pass) are now included, so the crop count went up; confirm the
      extra ones are music and not table rows.
- [ ] Read three chapters on the Bigme and note failures (manual acceptance).

`s2e preview --pages ...` shows the PDF page and its EPUB content side by side;
use it for the checks above instead of loading the EPUB on the device.

## Scanned quality

- [ ] Sample OCR errors on prose pages and decide between `tessdata_fast` and
      `tessdata_best`.
- [ ] Some low-contrast systems are missed (the top example on printed page 89
      is one). Tune the run threshold, band or per-page binarisation.
- [ ] Scans vary between 150 and 200 dpi; narrow systems stop below the 1400 px
      target. Confirm the crops are legible on the device.
- [ ] Full-conversion check of the scanned book's chapter marks and dropped
      running headers; the acceptance sample only covers printed pages 25–35.
      Chapter 12 of the other book is a concrete miss (see Chapter titles).
- [ ] The pre-existing OCR layer is ignored. Keep it as a layout hint only if
      Tesseract's boxes prove insufficient.

## Web deployment (Railway)

- [ ] Write the spec for a hosted editor: bind `0.0.0.0:$PORT`, upload a PDF,
      keep projects on a volume, auth/token, cleanup. Railway Hobby allows it
      (5 GB volume, 50 services, USD 5 credit), but the local editor is not
      deployable as-is.
- [ ] Decide single-user hosted instance vs read-only demo.

## Detection parameters and crop rules

- [ ] Crops sometimes leave out part of the system and sometimes include prose
      beside the staff. The fix is parameterised engine geometry (margin x, margin
      y, vertical and horizontal bounds), not more ad-hoc rules.
- [ ] Captions such as `Ejemplo 3-113` repeat in the output (text plus the
      same label inside/near the crop). Deduplicate: one copy, as text.
- [ ] Expose these parameters once the engine structure is settled, so the app
      can tune them per book. Do not hardcode another round of constants.

## App — left for later

- [ ] Region split/merge and manual system assignment in the editor.
- [ ] Side text: move absorbed notation blocks back into the text flow and vice
      versa; edit chords, lyrics and instrument names.
- [ ] Text formatting and EPUB style controls.
- [ ] Capture/scanning UX (the way the user wants to tune it later).


