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

## Output color

- [ ] Grayscale or color output, chosen per project: setting, `convert`/`preview`/
      `edit` flags and an editor control. Color e-ink readers (Bigme B6 Pro) can
      show it; covers and photos are currently flattened to 8-bit grayscale.
      Detection stays grayscale; only crops, figures and the cover change. EPUB
      and CBZ. The `8-bit grayscale PNG` invariant and its specs change with it.

## Figures and front matter

- [ ] Detection only looks for staves. The cover (physical page 0) yields a
      random strip of the artwork plus stray text fragments, and the title page's
      full-page photo (page 1) is dropped entirely: only its text survives.
- [ ] Add an independent figure detector, separate from the score detector, that
      captures photos and illustrations whole.
- [ ] Diagrams are the same gap: the circle of fifths (`Ejemplo 2-20`, physical
      page 37) is neither a figure nor a system, so every label becomes a stray
      paragraph (`C`, `G`, `Bb`, `Ciclo de Quintas`…) and only a fragment is
      imaged. A diagram is one image, and its labels are absorbed with it.
- [ ] Emit full-page images in reading order, in place: a page that is one image
      produces one image, not a band of it.
- [ ] Images never overlap text: a figure absorbs every text block it intersects
      (labels, captions, prose), so nothing is duplicated and no stray line is
      left behind. A region and text are disjoint by construction.
- [ ] Front matter needs page kinds of its own (image, text, mixed): cover,
      title, copyright, index and dedication currently fall through the score
      path.

## Reading order

- [ ] Two-column pages interleave their text: the dedication (physical page 6)
      mixes words from both columns. Order blocks by column band, then by line;
      add a synthetic two-column fixture that fails today.
- [ ] Drop caps are extracted as their own block and land inside the text
      (`R epasa`, physical page 37; also page 9). Join the initial to its word or
      drop it.
- [ ] Recheck the index (physical pages 3–4) and other multi-column pages after
      the fix.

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
- [ ] Eleven pages (42, 58, 178, 186, 203, 218, 219, 225, 297, 312, 374) still
      flag a crop that touches a text block beside or above the staff: one
      rectangle cannot take the notation and leave the prose out. They need the
      ink-based crop below. The report flags area overlap only, so these are
      real, not edge noise.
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

## System grouping

- [ ] Group staves by shared bars and braces, not only by the vertical gap. On
      physical page 54 (`Ejemplo 3-15`) a melody staff plus a bracketed piano
      pair is split apart: 4 systems detected, 2 real ones of 3 staves each. A
      vertical run that connects two staves (barline, brace) proves they belong
      to the same system, even when the gap exceeds the grouping threshold.

## Detection parameters and crop rules

- [ ] Analysis under the staff is left out of the crop and becomes a vertical
      list of text: Roman numerals and `tonalidad de D/E` (physical page 34,
      `Ejemplo 2-13`). It is notation annotation: the crop extends over it and
      the blocks are absorbed. Prose still stops the crop.
- [ ] Chord symbols are sliced by the top edge (physical page 62,
      `Ejemplo 3-42`): the fixed 1.5-staff-height cap sits inside the symbols,
      which are ink here and not text blocks. Extend over contiguous ink up to a
      bounded reach, stopping at a blank band or a block that must stay text.
- [ ] Crops sometimes leave out part of the system. The fix is parameterised
      engine geometry (margin x, margin y, vertical and horizontal bounds), not
      more ad-hoc rules.
- [ ] Expose these parameters once the engine structure is settled, so the app
      can tune them per book. Do not hardcode another round of constants.

## App — left for later

- [ ] Manual figure capture: draw a box over a diagram, photo or artwork and mark
      it as an image. It exports whole, absorbs the text it touches, and is the
      escape hatch when automatic detection misses a figure.
- [ ] Region split/merge and manual system assignment in the editor.
- [ ] Side text: move absorbed notation blocks back into the text flow and vice
      versa; edit chords, lyrics and instrument names.
- [ ] Text formatting and EPUB style controls.
- [ ] Capture/scanning UX (the way the user wants to tune it later).


