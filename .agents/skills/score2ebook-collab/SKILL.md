---
name: score2ebook-collab
description: Use when the user asks to open, show, or share the live score2ebook session, app, or project (for example "open the session", "open the app", "open the project", "show me", "abre la sesión", "abre la app", "abre el proyecto"), or when working collaboratively on the same s2e instance while the user may navigate pages and edit concurrently
---

# Score2ebook Collaborative Session

Open the user's GUI on the same live `s2e` session the agent is using, and work
safely while the user navigates and edits the same document concurrently.

## When to use

Load this skill when the user asks to see the work — "open the session", "open
the app", "open the project", "show me", "abre la sesión", "abre la app", "abre
el proyecto", or similar — or whenever the user is reviewing pages in parallel
with the agent. Load `score2ebook` for the JSON-lines/API contract.

## Open the same live instance

Use the session that is already running; never create a second one just to show
the GUI.

- If an interactive `s2e api` session is already running, open it with:

  ```bash
  s2e open
  ```

  This opens the browser on the newest live session, which is normally the
  agent's own session when it is the most recently started one.
- When several sessions are live, inspect them and select yours by port:

  ```bash
  s2e open --list
  s2e open --port <port>
  ```

  `--list` prints one line per live session: kind, PID, port, source path and
  URL. Match the source/project and the port printed on stderr as
  `editor: http://127.0.0.1:<port>/edit` when the session started.
- When starting a new interactive session and the user wants to see it right
  away, start it with `--open`:

  ```bash
  s2e api --source book.S2E --mode jsonl --open
  ```

- Do **not** launch `s2e edit`, a second `s2e api`, or a `convert`/`bundle`
  command to show the project. A separate process has its own in-memory
  document and diverges from the agent's session.
- If `s2e open --list` shows no matching live session, tell the user that an
  interactive session must stay running to share it. Do not pretend a separate
  editor is the same instance.
- `s2e open` only opens the browser; it does not end or mutate the session. On
  failure, print the URL from the error so the user can open it manually.

## Report presence

The browser shows which page the agent is looking at as an `Agent · p. N` chip
with a jump action. Report your page before inspecting or editing it:

```json
{"protocol":1,"id":"presence","method":"PUT","path":"/api/presence","body":{"client":"agent","page":0}}
```

In the REPL use `presence 0`. Page indices are zero-based and must be loaded
pages. Update the presence whenever you move to another page.

Read `GET /api/meta` and inspect `presence.user.page` to learn where the user is
reviewing. Do not assume the user is following your page: their navigation is
independent, and clicking the chip only moves them when they choose to.

## Work with a concurrent user

Both sides share one live document, undo history, settings, save and export.
The user can edit pages while the agent is working, and the browser refreshes
the current page when the agent changes it.

- Before acting, check for unseen changes from the user or other clients. MCP
  tools do this automatically and may return a short change notice instead of
  executing; re-read the affected state and retry after acting on it. Raw
  JSONL/HTTP clients can send `X-S2E-Client` and query
  `GET /api/changes?since=<seq>`; the journal summaries name the page or global
  change.
- Re-read `GET /api/page/{index}` and `GET /api/meta` immediately before every
  mutation. The browser edits happen in the same state; a stale page payload
  (text array, regions array, flow) overwrites the current state because the
  last write wins.
- Report the page and say in your reply what you are about to change, then
  verify the response (`ok: true`, returned page/meta).
- If a write returns an error or a conflict-like result, re-read the page and
  retry from current state instead of re-sending the old payload.
- The user may change the page, regions, text, review state, or settings while
  you work; do not cache page contents across steps.
- The user's page history is shared; do not rely on undo/redo counts you read
  earlier.

## Announce global actions

- Tell the user before saving or exporting; both operates on the shared
  session and the result is visible to both sides.
- **Never run `POST /api/detect` without explicit user confirmation.** It
  discards manual edits and review state from both sides, including the user's
  in-progress changes.
- Keep stdout clean in JSON-lines mode. The editor URL, detection progress and
  browser warnings go to stderr; never mix them into protocol output.
- Do not close stdin, quit the REPL, or terminate the `s2e api` process while
  the user is reviewing in the browser. If you must stop, tell the user first.

## Collaboration checklist

1. Ensure the interactive session is running; ask before starting one if the
   user has in-memory work to preserve.
2. Open the same instance with `s2e open` (or `--port <port>` when needed).
3. Report `agent` presence before each page you inspect or edit.
4. Check `presence.user.page` so you know where the human is.
5. Re-read the page and meta before editing; apply one coherent change at a
   time and confirm the response.
6. Tell the user before saving, exporting, or stopping the session.
7. Keep the session alive until the user is done reviewing.

## Guardrails

- Do not start a duplicate `s2e edit`, `s2e api`, or conversion to "open the
  app".
- Do not assume the user follows your page; never move their view except by
  their click on the presence chip.
- Do not edit from a stale full-page payload; re-read first.
- Do not run `/api/detect` without explicit confirmation.
- Do not kill or close the shared session while the user is reviewing.
- Do not expose or copy the user's book content outside the session.
