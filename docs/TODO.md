# TODO

Live backlog. Not a history: no dates, no "done" entries, no changelog. When
every item in a section is complete, delete the section. Specifications belong
in `docs/superpowers/specs/`; this file only says what is still missing and
where it is specified.

## Editor

- [ ] Shaded-panel pages (the dedication, page iv) still go through OCR and
      produce garbage; use the page image when a scan has a large filled panel
      and the words are short and scattered, or when mean confidence is low.


- [ ] A manual region drawn over an existing score region duplicates the crop
      and can scramble the flow order; reject or merge overlapping regions.

## Manual acceptance

- [ ] Read three chapters on the Bigme and spot-check the crops per chapter
      (narrow staves are included now; confirm the extra crops are music and
      not table rows). `s2e preview --pages ...` shows the PDF page and its
      EPUB content side by side.
- [ ] Validate the real-size previews on Windows (WMI) and Linux (`xrandr`)
      hardware; macOS is already verified. Wayland and a remote web client
      stay estimated.

## Releases

- [ ] The release workflow only produced the source archives. Fix it so a tag
      attaches the `s2e` binaries and the app bundles, then verify the run.

## Deferred — Web deployment (Railway)

Status: deferred indefinitely by decision. The hosted editor is not planned;
revisit only if that changes. The two items below are kept for that case.

- [ ] Write the spec for a hosted editor: bind `0.0.0.0:$PORT`, upload a PDF,
      keep projects on a volume, auth/token, cleanup. Railway Hobby allows it
      (5 GB volume, 50 services, USD 5 credit), but the local editor is not
      deployable as-is.
- [ ] Decide single-user hosted instance vs read-only demo.
