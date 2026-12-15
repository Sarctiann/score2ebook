# Score2ebook headless API reference

## CLI

```bash
s2e api --source <PDF|S2E> [options]
s2e api --source <PDF|S2E> --method <METHOD> --path <PATH> [--body <JSON>]
s2e api --source <PDF|S2E> --mode jsonl
s2e api --source <PDF|S2E> --mode repl
```

Opening options:

- `--project <S2E>` reuses an existing bundle with a PDF source.
- `--pages <spec>` selects physical pages such as `1-10` or `12,40,45-48`.
- `--output <EPUB|CBZ>` sets the default export path.
- `--dpi`, `--target-width`, `--screen-height`, and `--color-mode` override render
  settings.
- Interactive modes (`jsonl` and `repl`) always serve the shared editor on
  `127.0.0.1` and register it while the process is alive. The editor URL is
  printed to stderr (`editor: http://127.0.0.1:<port>/edit`).
- `--port <u16>` fixes the interactive server port (default ephemeral `0`).
- `--open` opens the interactive session's editor URL in the default browser
  immediately; if opening fails a warning goes to stderr and the session keeps
  running.

`--method` and `--path` must be supplied together. `--body` is valid only in
one-shot mode; one-shot mode also rejects `--open` and `--port`. One-shot mode
starts no server, writes no session registration, prints one compact response
and exits with status 1 when the router returns a non-2xx status.

## Opening a live session with `s2e open`

```bash
s2e open                 # open the newest live session in the browser
s2e open --list          # kind, pid, port, source, url per line
s2e open --print         # print the selected URL without opening a browser
s2e open --port 8765     # select a live session by port
```

Every interactive `s2e` run registers its live HTTP session under the config
directory: `edit`, `api` (jsonl/repl), `preview`, the launcher, and the desktop
app. Entries are removed on clean exit and stale entries (dead PID or closed
port) are pruned when `s2e open` scans them. `s2e open --list` prints lines as
`<kind>\t<pid>\t<port>\t<source-or-->\t<url>`. With no live session, `s2e open`
exits 1 with `no live s2e sessions`.

## JSON-lines request

```json
{"protocol":1,"id":"meta","method":"GET","path":"/api/meta"}
```

| Field | Required | Meaning |
| --- | --- | --- |
| `protocol` | yes | Currently `1`. |
| `id` | yes | String copied into the response. |
| `method` | yes | Router method, normally `GET`, `POST`, or `PUT`. |
| `path` | yes | Editor route, optionally with a query string. |
| `body` | no | JSON value serialized as the request body. |

## JSON-lines response

```json
{"protocol":1,"id":"meta","ok":true,"status":200,"content_type":"application/json","body":{"pages":[]}}
```

```json
{"protocol":1,"id":"missing","ok":false,"status":404,"content_type":"text/plain; charset=utf-8","body":"page not loaded","error":{"code":"http_error","message":"page not found"}}
```

Response fields:

- `protocol`: currently `1`.
- `id`: request id, or `null` when an invalid line has no readable id.
- `ok`: true for status 200–299.
- `status`: router status.
- `content_type`: response media type.
- `body`: JSON value, text string, base64 string, or `null`.
- `encoding`: `"base64"` for binary bodies.
- `filename`: present for attachment responses.
- `error`: present for non-2xx responses.

Invalid JSON, unsupported protocol versions, and malformed requests return
`status: 400`, `error.code: "invalid_request"`, and do not end the session.

## Routes

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/api/meta` | Pages, settings, paths, progress, unresolved count. |
| `GET` | `/api/changes?since=<seq>` | Ordered journal of successful mutations after `seq`, excluding the caller's `X-S2E-Client`. |
| `GET` | `/api/page/{index}` | Full page model and resolved flow. |
| `GET` | `/api/page/{index}/preview` | Rendered page preview HTML. |
| `GET` | `/pdf/{index}.png` | Page image as PNG. |
| `GET` | `/api/page/{index}/regions/{id}.png` | Crop image. |
| `PUT` | `/api/page/{index}/regions` | Replace the region array. |
| `PUT` | `/api/page/{index}/text` | Replace all text-block strings. |
| `PUT` | `/api/page/{index}/flow` | Replace explicit page flow. |
| `POST` | `/api/page/{index}/edit` | Apply one structural edit. |
| `POST` | `/api/page/{index}/text-box` | Regroup or split text inside a rectangle. |
| `PUT` | `/api/page/{index}/review` | Set one page's review status. |
| `POST` | `/api/page/{index}/undo` | Undo one page edit. |
| `POST` | `/api/page/{index}/redo` | Redo one page edit. |
| `GET` | `/api/review` | Review queue with findings. |
| `POST` | `/api/review/resolve` | Resolve all pending pages, optionally by kind. |
| `PUT` | `/api/settings` | Replace the full settings object from meta. |
| `POST` | `/api/settings/save` | Persist preferences outside the project. |
| `PUT` | `/api/ui` | Update view settings. |
| `PUT` | `/api/presence` | Report the current page for `"agent"` or `"user"`. |
| `POST` | `/api/save` | Save the current project or bundle. |
| `POST` | `/api/detect` | Re-run detection and discard manual edits. |
| `POST` | `/api/export` | Export EPUB or CBZ. |
| `GET` | `/download/project` | Download a prepared project bundle. |
| `GET` | `/download/output` | Download prepared output bytes. |

## Page model

`GET /api/page/{index}` returns:

- `page`, `size`, `kind`, `columns`;
- `systems`, `regions`, `text`, `absorbed`;
- `findings`, `review`, `flow`;
- `revision` and `history` counts.

Each text block has `id`, `rect`, `text`, and `kind`. Each region has `id`,
`kind`, `rect`, `system_ids`, `caption`, `source`, and `angle_deg`.

## Text replacement

`PUT /api/page/{index}/text` expects an array of strings with exactly one entry
per current text block, in the current order.

```json
{"protocol":1,"id":"text","method":"PUT","path":"/api/page/0/text","body":["First","Second"]}
```

## Structural edits

`POST /api/page/{index}/edit` accepts one operation:

```json
{"op":"merge","kind":"text","ids":[1,2]}
{"op":"merge","kind":"region","ids":[1,2]}
{"op":"split","kind":"text","id":1,"axis":"vertical","at":220.0}
{"op":"split","kind":"region","id":1,"axis":"horizontal","at":300.0}
{"op":"region","id":1,"kind":"figure"}
{"op":"region","id":1,"kind":null}
{"op":"figure","block":1}
{"op":"set_kind","block":1,"kind":"note"}
```

Use IDs from the latest page response. `kind: null` on a region turns it back
into text and releases the blocks it absorbed.

## Flow replacement

`PUT /api/page/{index}/flow` expects the complete ordered reference list:

```json
{"protocol":1,"id":"flow","method":"PUT","path":"/api/page/0/flow","body":{"flow":[{"kind":"text","block":1},{"kind":"region","region":2},{"kind":"text","block":3}]}}
```

References must be unique and must name existing blocks or regions.

## Text recovery

`POST /api/page/{index}/text-box` expects a rectangle in PDF points:

```json
{"protocol":1,"id":"textbox","method":"POST","path":"/api/page/0/text-box","body":{"rect":{"x0":40.0,"y0":100.0,"x1":220.0,"y1":180.0}}}
```

## Review

```json
{"protocol":1,"id":"review","method":"GET","path":"/api/review"}
```

```json
{"protocol":1,"id":"resolve","method":"POST","path":"/api/review/resolve","body":{}}
```

```json
{"protocol":1,"id":"resolve-one","method":"POST","path":"/api/review/resolve","body":{"kind":"region_clips_block"}}
```

```json
{"protocol":1,"id":"page-review","method":"PUT","path":"/api/page/0/review","body":{"status":"resolved","record":true}}
```

Export reports `unresolved` but does not block on pending pages.

## Live change journal

Successful document/workflow mutations (page edits, review, settings, save,
export, detect) append a short entry to an in-memory bounded log (256 entries).
View-state (`/api/ui`) and presence/status updates are intentionally not
journaled. Each entry has `seq`, `at`, `client`, `kind`, `page` (zero-based or
`null`) and `summary`, for example:

```json
{"seq": 4, "at": 1797359999999, "client": "user", "kind": "page.text", "page": 12, "summary": "page index 12: text edited"}
```

Requests may carry `X-S2E-Client` (`user` for the browser, `api` for `s2e api`,
or an agent-specific id). `GET /api/changes?since=<seq>` returns:

```json
{"latest": 4, "truncated": false, "changes": [ /* entries with seq > since from other clients */ ]}
```

Omit `since` to get only `latest` (used to initialize an agent cursor). Invalid
`since` returns `400`. `truncated: true` means older entries were evicted before
`since`. The MCP bridge checks this route before every connected tool call and
returns a notice without executing if unseen external changes exist; it
excludes its own `mcp-<pid>` client so its edits are not re-announced.

## Presence

Report which page a client is looking at:

```json
{"protocol":1,"id":"presence","method":"PUT","path":"/api/presence","body":{"client":"agent","page":0}}
```

`client` is `"agent"` or `"user"`; `page` is a zero-based loaded page index.
Unknown clients/pages or invalid JSON return `400`. The write is accepted while
detection runs, never bumps page revisions, and is not persisted in the project.

`GET /api/meta` includes:

```json
"presence": {
  "agent": {"connected": true, "page": 0, "status": "idle"},
  "user": {"page": 4}
}
```

Missing entries are `null`. For `client: "agent"`, `PUT /api/presence` accepts
an optional loaded `page`, an optional `status` (`idle`, `working` or `error`),
or `connected: false` to clear the agent presence; fields not sent are kept.
Agents report their page with `client: "agent"` and can read
`presence.user.page` to see where the user is reviewing. The browser shows the
agent badge (`Agent · p. N` or `Agent · connected`) with status colors, a
same-page marker, and reports the user's page itself.

## Settings

Read the full `settings` object from `GET /api/meta`, modify it, then send the
whole object to `PUT /api/settings`. The router validates ranges, colors, and
the BCP-47 language tag.

## Save and export

For an existing bundle:

```json
{"protocol":1,"id":"save","method":"POST","path":"/api/save","body":{}}
```

For a PDF-only session:

```json
{"protocol":1,"id":"save","method":"POST","path":"/api/save","body":{"bundle":"book.S2E"}}
```

Export:

```json
{"protocol":1,"id":"export","method":"POST","path":"/api/export","body":{"output":"book.epub"}}
```

Use a `.cbz` output path for CBZ. Export saves the project before rendering.

## REPL

Start with:

```bash
s2e api --source book.S2E --mode repl
```

Commands:

```text
meta
review
page 0
get /api/meta
request GET /api/meta
request PUT /api/settings '<full settings JSON>'
edit 0 '{"op":"set_kind","block":1,"kind":"note"}'
regions 0 '<regions JSON>'
text 0 '["First","Second"]'
flow 0 '{"flow":[{"kind":"text","block":1},{"kind":"region","region":2}]}'
textbox 0 '{"rect":{"x0":40,"y0":100,"x1":220,"y1":180}}'
undo 0
redo 0
resolve
resolve '{"kind":"region_clips_block"}'
settings
settings '<full settings JSON>'
save book.S2E
export book.epub
detect
presence 0
help
quit
```

The REPL pretty-prints JSON and summarizes binary bodies instead of printing
base64. `presence <page>` sends `PUT /api/presence` with `client: "agent"`.
