# TODO

Live backlog. Not a history: no dates, no "done" entries, no changelog. When
every item in a section is complete, delete the section. Specifications belong
in `docs/superpowers/specs/`; this file only says what is still missing and
where it is specified.

## Known defects / polish

- [ ] Scanned book: confirm the 15 design pages chosen by the image fallback
      should be images rather than text.
- [ ] Scanned book: the only crop under 800 px is 518 px (a two-note chord);
      confirm it is legible or raise its scale.
- [ ] App: read the display's physical size on Windows (EDID) and X11
      (`xrandr`) so the 6/7/10" previews show their real size there too; macOS
      already reads it with CoreGraphics. Wayland and a remote web client keep
      the 96 dpi estimate until they can be read.

## Manual acceptance

- [ ] Read three chapters on the Bigme and spot-check the crops per chapter
      (narrow staves are included now; confirm the extra crops are music and
      not table rows). `s2e preview --pages ...` shows the PDF page and its
      EPUB content side by side.

## Deferred — Web deployment (Railway)

Status: deferred indefinitely by decision. The hosted editor is not planned;
revisit only if that changes. The two items below are kept for that case.

- [ ] Write the spec for a hosted editor: bind `0.0.0.0:$PORT`, upload a PDF,
      keep projects on a volume, auth/token, cleanup. Railway Hobby allows it
      (5 GB volume, 50 services, USD 5 credit), but the local editor is not
      deployable as-is.
- [ ] Decide single-user hosted instance vs read-only demo.
