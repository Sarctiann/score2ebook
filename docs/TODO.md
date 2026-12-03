# TODO

Live backlog. Not a history: no dates, no "done" entries, no changelog. When
every item in a section is complete, delete the section. Specifications belong
in `docs/superpowers/specs/`; this file only says what is still missing and
where it is specified.

## Where to continue

1. Redesign automatic figure detection. The ink pass is off; the hybrid
   (embedded image rects for photos, vector drawing paths for diagrams) is the
   biggest content gap.
2. Start screen and `.S2E` support in `s2eUI`, so the desktop app opens a
   bundle without the CLI.
3. Crop geometry: fourteen pages still flag a crop that clips a text block, and
   the margins are still ad-hoc. Parameterise them per book.
4. Scanned quality: drop caps, low-contrast systems and the OCR model choice.
5. Report flags for the failures that are still invisible, plus the index and
   chapter checks.
6. Web deployment, region split/merge, side text and capture UX.

## Conversion performance

- [ ] Render pages at the largest scale the page's crops need instead of a flat
      300 dpi, if conversions still feel slow. Do not touch PNG compression: it
      is 0.5 s of the total and it is an output invariant. Measured on the
      537-page born-digital book (release, current code): 51 s total, including
      OCR on its 21 scanned pages. A debug build is ~20× slower, so the README
      insists on `--release`.

## Figures and front matter

- [ ] Automatic figure detection is paused. The ink-outside-text pass found the
      title photo and the circle of fifths, but it also captured the index's
      decorative header, the chapter-contents panel and the dedication's drop
      cap, and absorbed their prose. Redesign around embedded image rects for
      photos and vector drawing paths for diagrams; the current module and tests
      stay unwired until then. Requirements: one image per photo/diagram, labels
      absorbed, full-page images emitted in reading order, and images never
      overlapping text.
- [ ] Front matter needs page kinds of its own (image, text, mixed): cover,
      title, copyright, index and dedication currently fall through the score
      path.

## Reading order

- [ ] Read the index (report pages 3-4) and other multi-column pages: the
      dedication's drop cap is fixed, but the index has not been checked.

## Chapter titles

- [ ] Use the PDF outline when a book has one; neither target book does, so the
      path is unimplemented and untested.
- [ ] Extract the italic subtitle when it is typeset separately: the nav says
      `CAPÍTULO CUATRO`, not `CAPÍTULO CUATRO — Cómo practicar las escalas`.
      Some chapters already carry it (`CAPÍTULO UNO Teoría básica`).
- [ ] Chapter 12 (printed pages 259–260) is scanned and its OCR heading does not
      reach the nav; the full conversion skips from CAPÍTULO ONCE to CAPÍTULO
      TRECE. Check the scan's text and heading on those pages.

## Quality checks on the converted book

- [ ] 181 pages produce no regions. Verify none of them is a music page that
      detection missed; the report only flags pages that had systems.
- [ ] Check that front matter, index and title pages still emit their text.
- [ ] Fourteen report pages flag a crop that clips a text block:
      58, 171, 178, 186, 203, 218, 219, 225, 283, 295, 297, 312, 374, 423. One
      rectangle cannot take the notation and leave the prose out; they need the
      ink-based crop below. The report flags area overlap only, so these are
      real, not edge noise.
- [ ] Two report pages (488, 493) flag a wide/narrow region aspect outlier;
      confirm they are music and not table rows or a missed diagram.
- [ ] Eyeball a sample of crops per chapter: narrow staves (found only by the
      fragment pass) are now included, so the crop count went up; confirm the
      extra ones are music and not table rows.
- [ ] Add report flags for the failures that are still invisible: a notation
      label left outside every crop, a page image dropped, and scrambled reading
      order. The region/text invariants already have flags.
- [ ] Read three chapters on the Bigme and note failures (manual acceptance).

`s2e preview --pages ...` shows the PDF page and its EPUB content side by side;
use it for the checks above instead of loading the EPUB on the device.

## Scanned quality

- [ ] Sample OCR errors on prose pages and decide between `tessdata_fast` and
      `tessdata_best`. The scanned cover is a known miss: its display title
      (`TEORÍA`) and the script line ("El Autor …") do not reach the OCR. The
      cover ships as an image so the book is unaffected; the same decorative
      fonts may appear inside scanned pages.
- [ ] Scanned drop caps are skipped by Tesseract: physical page 5 starts
      "e tenido" because the huge `H` is read as a graphic. The glyph cropped
      tightly does OCR as `H` with `--psm 8`; recovering it needs a connected
      component pass to find its box (a per-line window took slices and made up
      letters).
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
      keep projects on a volume, auth/token, cleanup. Railway Hobby allows it (5
      GB volume, 50 services, USD 5 credit), but the local editor is not
      deployable as-is.
- [ ] Decide single-user hosted instance vs read-only demo.

## Detection parameters and crop rules

- [ ] Crops sometimes leave out part of the system. The fix is parameterised
      engine geometry (margin x, margin y, vertical and horizontal bounds), not
      more ad-hoc rules.
- [ ] Expose those parameters once the engine structure is settled, so the app
      can tune them per book. Do not hardcode another round of constants.

## CLI

- [ ] `s2e bundle <pdf> --project <json> --out book.S2E` (and `--reuse`) to pack
      an existing project without opening the editor.
- [ ] Teach `s2e gui` and `s2eUI` to open `.S2E` bundles; the file picker still
      asks for a PDF.

## App — left for later

- [ ] Start screen for the editor: pick the source PDF or `.S2E` bundle, the
      page range and the destination inside the app instead of relying on the
      CLI's `--pages`, `--project` and `--out`.
- [ ] Region split/merge and manual system assignment in the editor.
- [ ] Side text: move absorbed notation blocks back into the text flow and vice
      versa; edit chords, lyrics and instrument names.
- [ ] Capture/scanning UX (the way the user wants to tune it later).
