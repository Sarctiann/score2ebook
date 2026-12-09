# TODO

Live backlog. Not a history: no dates, no "done" entries, no changelog. When
every item in a section is complete, delete the section. Specifications belong
in `docs/superpowers/specs/`; this file only says what is still missing and
where it is specified.

## Release readiness

- [ ] Bundle Tesseract and its Spanish traineddata with the CLI and `s2eUI` (or
      document the install as a hard prerequisite) so a clean macOS, Windows or
      Linux install can process scanned pages. OCR currently calls the system
      `tesseract` binary.
- [ ] Confirm the release licence: the workspace and MuPDF are AGPL-3.0-only.
      GitHub releases with source and binaries are compatible; port `pdf.rs` to
      pdfium only if a non-AGPL build (for example an app store) is wanted.
- [ ] Add a GitHub Actions release workflow on tags: build `s2e` and `s2eUI`
      for macOS (arm64 and x86_64), Windows and Linux, attach the CLI binaries
      and app bundles, sign/notarise macOS with secrets, and smoke-test a clean
      install.

## Known defects / polish

- [ ] Scanned book: a repaired drop cap can leave an extra OCR capital
      (`Los Iacordes`, page 23); drop the stray cap in the repair.
- [ ] Scanned book: confirm the 15 design pages chosen by the image fallback
      should be images rather than text.
- [ ] Scanned book: the only crop under 800 px is 518 px (a two-note chord);
      confirm it is legible or raise its scale.
- [ ] App: read the display's physical size on Windows (EDID) and X11
      (`xrandr`) so the 6/7/10" previews show their real size there too; macOS
      already reads it with CoreGraphics. Wayland and a remote web client keep
      the 96 dpi estimate until they can be read.

## Manual acceptance

- [ ] Eyeball a sample of crops per chapter: narrow staves are included now;
      confirm the extra crops are music and not table rows.
- [ ] Read three chapters on the Bigme and note failures.

`s2e preview --pages ...` shows the PDF page and its EPUB content side by side;
use it for the checks above instead of loading the EPUB on the device.

## Performance

- [ ] If conversions feel slow, render pages at the largest scale their crops
      need instead of a flat 300 dpi. Keep PNG compression untouched: it is
      cheap and an output invariant.

## Deferred — Web deployment (Railway)

Status: deferred indefinitely by decision. The hosted editor is not planned;
revisit only if that changes. The two items below are kept for that case.

- [ ] Write the spec for a hosted editor: bind `0.0.0.0:$PORT`, upload a PDF,
      keep projects on a volume, auth/token, cleanup. Railway Hobby allows it
      (5 GB volume, 50 services, USD 5 credit), but the local editor is not
      deployable as-is.
- [ ] Decide single-user hosted instance vs read-only demo.
