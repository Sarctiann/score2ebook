---
name: score2ebook
description: Use when converting, inspecting, editing, reviewing, or exporting music-theory PDFs or .S2E bundles with score2ebook, especially through the headless CLI API, JSON-lines sessions, REPL, or agent workflows
---

# Score2ebook

Use score2ebook to turn music-theory PDFs into reflowable EPUB 3 or CBZ while
keeping notation inside images. The same detected project can be inspected and
edited through the desktop app, browser, CLI, or a headless agent session.

## Core invariants

- Notation never becomes text. Chord symbols, lyrics, dynamics, fingerings,
  rehearsal marks, note names, and other staff-attached content stay in the
  score image.
- Page indices are zero-based.
- Coordinates are PDF points, origin top-left, y growing downward.
- Detection is deterministic and local. No network access is required.
- A `.S2E` bundle carries the source PDF and the decisions; reuse it to avoid
  re-detection.

## Choose the interface

| Need | Command |
| --- | --- |
| Batch conversion | `s2e convert <pdf-or-s2e> --out book.epub` |
| Create a reusable project | `s2e bundle book.pdf --out book.S2E` |
| One headless request | `s2e api --source book.S2E --method GET --path /api/meta` |
| Long-lived agent session | `s2e api --source book.S2E --mode jsonl` (add `--open` to open the browser now) |
| Human terminal session | `s2e api --source book.S2E --mode repl` |
| Visual review | `s2e edit book.S2E` or `s2e preview book.S2E` |
| Open the GUI on a live session | `s2e open` (`--list`, `--print`, `--port <port>`) |

Read `references/api.md` for the full JSON-lines contract, routes, payloads, and
REPL commands. Load `score2ebook-collab` when the user asks to open or show the
session, app or project, or when reviewing collaboratively with a concurrent
user who may navigate and edit pages.

For slice ("tomo") workflows, load the dedicated skills: `score2ebook-slices`
for splitting a PDF or `.S2E` into progressive slices, `score2ebook-translate`
for translating one slice with `<<traducción>>` blocks, and `score2ebook-merge`
for merging slices back into a plain project.

For prose or technical books (headings, figures, formula regions, code listings
and auditable text repair), select `--mode book` or let `--mode auto` resolve
the PDF, and load `score2ebook-book`. The resolved mode is stored in
`settings.detection_mode`; `--mode` is not used with a `.S2E` bundle. Code
blocks and formula regions are never translated.

## Mandatory agent loop

1. **Protect the source.** Work on a copy of the PDF or bundle. Never overwrite
   the only copy of a book.
2. **Open one session.** Use a single JSONL or REPL process for every mutation in
   the workflow. One-shot commands open a fresh session each time. Interactive
   sessions serve the same editor on loopback and register themselves, so the
   user can attach the GUI at any time with `s2e open`; use `--open` to open it
   immediately. The browser shows edits from either side and refreshes the
   current page when its revision changes.
3. **Report your page.** Before inspecting or editing a page, send
   `{"protocol":1,"id":"presence","method":"PUT","path":"/api/presence","body":{"client":"agent","page":N}}`
   so the browser shows where you are working. The user's page is in
   `GET /api/meta` under `presence.user`; come back to it when you need to know
   where the human is reviewing.
4. **Inspect metadata.** Request `GET /api/meta`; verify `ok`, `status`, loaded
   pages, settings, and any detection failure.
   When sharing the session with the user or another client, check for unseen
   changes before acting: MCP tools do this automatically and may return a
   short change notice instead of executing; raw HTTP/JSONL clients can send
   `X-S2E-Client` and query `GET /api/changes?since=<seq>`. On a notice,
   re-read the affected state and retry the action.
5. **Inspect the page.** Request `GET /api/page/{index}` before editing. Verify
   the page exists and use the IDs and order returned by the API.
6. **Inspect review state.** Request `GET /api/review` when findings may affect
   the result. Export does not block on unresolved pages.
7. **Edit the current state.** Send the complete payload expected by the route.
   Text replacement is a full array of strings, not a patch.
8. **Check every response.** Never assume a write succeeded. Confirm `ok: true`
   and inspect the returned page or metadata.
9. **Save explicitly.** For a bundle session, `POST /api/save` with `{}` rewrites
   the bundle. For a PDF-only session, provide `{"bundle":"book.S2E"}`.
10. **Export to an explicit path.** Use `.epub` or `.cbz`; verify the response and
   the file on disk.
11. **Close stdin.** EOF ends a JSONL session cleanly.

## JSON-lines essentials

```json
{"protocol":1,"id":"meta","method":"GET","path":"/api/meta"}
```

- One request object per line; one response object per line.
- `protocol` must be `1`; `id` is a caller-supplied string.
- `body` is optional and is serialized as JSON.
- stdout contains protocol responses only. Detection progress goes to stderr.
- JSON responses carry an object/array in `body`; text responses carry a string.
- Binary responses carry base64 in `body` and `encoding: "base64"`.
- A non-2xx response has `ok: false`, `status`, and `error`. The session remains
  usable after request errors.

## Text editing example

Inspect the page first:

```json
{"protocol":1,"id":"page","method":"GET","path":"/api/page/0"}
```

If `body.text` contains three blocks, replace the first text with:

```json
{"protocol":1,"id":"text","method":"PUT","path":"/api/page/0/text","body":["Agent edit","second block","third block"]}
```

The array length and order must match the current page. Do not send block objects
to this route.

## Save and export

```json
{"protocol":1,"id":"save","method":"POST","path":"/api/save","body":{}}
```

```json
{"protocol":1,"id":"export","method":"POST","path":"/api/export","body":{"output":"book.epub"}}
```

For a PDF-only session, save with an explicit bundle path:

```json
{"protocol":1,"id":"save","method":"POST","path":"/api/save","body":{"bundle":"book.S2E"}}
```

## Guardrails

- Do not invent page indices, block IDs, region IDs, or flow references.
- Do not convert notation into prose to make an edit easier.
- Do not use separate one-shot processes for an edit → save → export sequence.
- Do not ignore `ok: false`; read `error.message` and inspect current state.
- Do not export over the source PDF or an unrelated file.
- Do not treat unresolved review pages as automatically safe; inspect them when
  the output matters.
- Do not add network calls or model dependencies to a score2ebook workflow.
