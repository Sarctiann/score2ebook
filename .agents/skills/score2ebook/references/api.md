# Score2ebook headless API reference

## CLI

```bash
s2e api --source <PDF|S2E> [options]
s2e api --source <PDF|S2E> --method <METHOD> --path <PATH> [--body <JSON>]
s2e api --source <PDF|S2E> --mode jsonl
s2e api --source <PDF|S2E> --mode repl
s2e api --source <PDF> --mode book --transport jsonl
```

Opening options:

- `--project <S2E>` reuses an existing bundle with a PDF source.
- `--pages <spec>` selects physical pages such as `1-10` or `12,40,45-48`.
- `--mode auto|music|book` selects the detection mode for a PDF source; `auto`
  resolves to `music` or `book` and the concrete result is stored in
  `settings.detection_mode`. Omitted keeps the stored/config mode. On a `.S2E`
  source `--mode` is rejected with `--mode is not used with a .S2E bundle`.
  `s2e api` also keeps `--mode jsonl|repl` as the legacy transport spelling.
- `--transport jsonl|repl` selects the interaction transport explicitly; use it
  when a detection mode is also passed (`--mode book --transport jsonl`).
  Conflicting `--mode`/`--transport` values return `--mode and --transport
  disagree`.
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
| `GET` | `/api/meta` | Pages, `settings` (including `detection_mode`), paths, progress, unresolved count, `series` and `translation` metadata. |
| `GET` | `/api/changes?since=<seq>` | Ordered journal of successful mutations after `seq`, excluding the caller's `X-S2E-Client`. |
| `GET` | `/api/page/{index}` | Full page model (including `text_repair` and region `math`) and resolved flow. |
| `GET` | `/api/page/{index}/preview` | Rendered page preview HTML. |
| `GET` | `/pdf/{index}.png` | Page image as PNG. |
| `GET` | `/api/page/{index}/regions/{id}.png` | Crop image. |
| `PUT` | `/api/page/{index}/regions` | Replace the region array. |
| `PUT` | `/api/page/{index}/text` | Replace all text-block strings. |
| `PUT` | `/api/page/{index}/flow` | Replace explicit page flow. |
| `PUT` | `/api/page/{index}/translation` | Set page translation status and mark translated blocks. |
| `POST` | `/api/page/{index}/edit` | Apply one structural edit (including `add_translation`). |
| `POST` | `/api/page/{index}/text-box` | Regroup or split text inside a rectangle. |
| `PUT` | `/api/page/{index}/review` | Set one page's review status. |
| `POST` | `/api/page/{index}/undo` | Undo one page edit. |
| `POST` | `/api/page/{index}/redo` | Redo one page edit. |
| `GET` | `/api/review` | Review queue with findings. |
| `POST` | `/api/review/resolve` | Resolve all pending pages, optionally by kind. |
| `PUT` | `/api/settings` | Replace the full settings object from meta (including `detection_mode`); does not rewrite pages. |
| `POST` | `/api/settings/save` | Persist preferences outside the project. |
| `PUT` | `/api/ui` | Update view settings. |
| `PUT` | `/api/presence` | Report the current page for `"agent"` or `"user"`. |
| `PUT` | `/api/translation` | Set slice translation metadata (source/target languages and status). |
| `POST` | `/api/split` | Split the live project into `.S2E` slices on disk. |
| `POST` | `/api/merge` | Merge slice bundles into one plain `.S2E` project. |
| `POST` | `/api/save` | Save the current project or bundle. |
| `POST` | `/api/detect` | Re-run detection with `settings.detection_mode`, store the resolved mode and discard manual edits. |
| `POST` | `/api/export` | Export EPUB or CBZ. |
| `GET` | `/download/project` | Download a prepared project bundle. |
| `GET` | `/download/output` | Download prepared output bytes. |

## Page model

`GET /api/page/{index}` returns:

- `page`, `size`, `kind`, `columns`;
- `systems`, `regions`, `text`, `absorbed`;
- `findings`, `review`, `flow`, `translation`, `text_repair`;
- `revision` and `history` counts.

Each text block has `id`, `rect`, `text`, `kind`, and `translation` (`null` or
`{language, added, source_block}`). `kind` is one of `prose`, `heading`,
`subheading`, `list_item`, `note`, `running_header`, `caption`, `footnote` or
`code`; a `code` block keeps `\n` line separators and indentation and renders
preformatted. Each region has `id`, `kind` (`score`, `figure` or `formula`),
`rect`, `system_ids`, `caption`, `source`, `angle_deg`, and `math` (`null` or
`{display, latex}`). `math` is set on `formula` regions; `latex` stays `null`
in this version because no LaTeX is generated or validated. `page.text_repair`
is `null` or `{version: 1, blocks: [{block, original, repaired, rules}]}`, where
`block` is a `page.text` block id and `rules` contains `missing_space` and/or
`ligature`; untouched blocks are absent. `GET /api/meta` also exposes
`settings.detection_mode`, `series` (`null` or the slice record) and
`translation` (`null` or the project translation record).

## Book mode

- `settings.detection_mode` is `auto` (default), `music` or `book`. `auto`
  resolves to `music` when plausible staff systems are found on the probed pages
  and to `book` otherwise; the concrete result is stored after detection.
  `PUT /api/settings` accepts the enum without rewriting pages (an unknown value
  returns `400`), and `POST /api/detect` runs with the stored mode and stores the
  newly resolved value.
- Text blocks are headings, prose, list items, notes, footnotes, captions and
  `code`. Heading blocks drive `Document.chapters` (shown in `meta`) and slice
  `trailing_section` titles instead of repeated running headers; `code` blocks
  are never repaired or marked for translation.
- Legible regions are `formula` regions with `math: {display, latex: null}`.
  Their extracted glyphs live in `absorbed`, never in `page.text`, and their
  pixels use the normal crop route.
- Figures are `figure` regions with diagram labels absorbed and an adjacent
  `caption` block kept in `page.text` and copied to `region.caption`.
- Structural edits and `PUT /api/page/{index}/regions` use the project mode's
  ownership rules: in book mode a `figure` or `formula` region owns the text
  blocks whose centre falls inside its rectangle, while captions, running
  headers and code listings stay text. A kept formula region keeps its absorbed
  glyphs; only a removed region releases them. `PUT /api/page/{index}/regions`
  can adjust an existing region's rectangle (for example to cover a clipped
  formula or figure) and reabsorbs the newly covered blocks.
- `page.text_repair` records missing-space and ligature repairs with the block
  id, original text, repaired text and rules. The source PDF bytes never change,
  and rerunning repair is idempotent. There is no HTTP restore route; write the
  recorded `original` back with `PUT /api/page/{index}/text`.

## Text replacement

`PUT /api/page/{index}/text` expects an array of strings with exactly one entry
per current text block, in the current order. Block kinds, ids, geometry and
order are preserved. Changing a `heading` updates matching `Document.chapters`
mark titles on that page; changing a `caption` updates a matching
`region.caption`. Code blocks can be edited manually here, but they are never
marked as translated on the translation route. Formula glyphs are not in
`page.text`; they stay in `absorbed`.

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
{"op":"add_translation","rect":{"x0":40,"y0":300,"x1":320,"y1":360},"kind":"caption","text":"<<traducción>> Ejemplo 3-31","language":"en","after":{"kind":"region","region":3}}
```

Use IDs from the latest page response. `kind: null` on a region turns it back
into text and releases the blocks it absorbed. `set_kind` accepts every
`BlockKind` value, including `code`.

`add_translation` adds an adjacent normal text block in `page.text` for text
trapped inside an image (never `absorbed`). `kind` must be `prose`, `caption`,
`note` or `footnote`; the text must start with the literal `<<traducción>>`
marker followed by content; the rect must be inside the page and outside every
region rectangle; `after` must name an existing text block or region (omit it to
append at the end of flow). The new block gets
`translation: {language, added: true, source_block}`. Errors are plain text:
`translation block must start with <<traducción>>`,
`translation block must be placed outside image regions`, and
`no region <id> on this page` / `no text block <id> on this page`. When project
translation metadata exists, `language` must match its target.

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

## Slices and merge

`s2e split` writes progressive slices whose `project.json` carries `series`;
every slice copies `settings.detection_mode` from the parent project. For PDF
input `s2e split` accepts `--mode auto|music|book`, while `.S2E` input rejects
it with `--mode is not used with a .S2E bundle`. In book projects,
`trailing_section.title` comes from `Heading` blocks on the trailing page
(multiple headings joined with ` — `), never from repeated running headers. The
live equivalents use the current project and source PDF (no re-detection):

```json
{"protocol":1,"id":"split","method":"POST","path":"/api/split","body":{
  "out_dir":"/abs/dir",
  "pages_per_slice":100,
  "count":1,
  "start_page":0,
  "previous":"/abs/dir/book-slice-01.S2E"
}}
```

`out_dir` and `pages_per_slice` are required; `count` is `>= 1`;
`start_page` is a **zero-based** physical page index (CLI `--start-page` is
1-based); `previous` continues from a previous slice. The response is
`{series_id, slices: [{path, index, total, first_page, last_page, overlap_next,
trailing_section}], warnings}` and the live project is not mutated. Errors:
`pages_per_slice must be at least 1`, `count must be at least 1`,
`start_page cannot be combined with previous`,
`<path> is already a slice of series <id>; merge it into a plain project before splitting again`,
`previous source PDF does not match the input (sha256 <a> vs <b>)`,
`previous slice belongs to series <other>, expected <id>`; `409 detection is
still running` while detection runs. Within a slice, zero-based `first_page`/
`last_page`/`trailing_section.page` are physical PDF indices; CLI flags and
printed ranges are 1-based.

Merge inputs are slice bundles of one series; output is a plain project:

```json
{"protocol":1,"id":"merge","method":"POST","path":"/api/merge","body":{
  "inputs":["/abs/a.S2E","/abs/b.S2E"],
  "out":"/abs/book.S2E",
  "force":false,
  "on_conflict":"error"
}}
```

`on_conflict` is `error` (default), `first` or `last`; `--force`/`force` keeps
the first slice's PDF when source PDFs differ, after emitting a warning.
Response: `{path, pages, series_id, warnings}`. Errors include `out must end in
.s2e`, `at least one slice is required`,
`<path> is not a slice bundle (no series metadata); merge expects bundles created by s2e split`,
`slices belong to different series (<a> and <b>)`,
`slices have different languages (<a> and <b>)`,
`cannot merge translated and untranslated slices`, `duplicate slice index <n> in <path>`,
`slices leave a gap between pages <a> and <b>`,
`source PDF mismatch; pass --force to merge with the first slice PDF`,
`overlapping page <index> differs between slice <a> and slice <b>; pass --on-conflict first or --on-conflict last to choose`,
and `chapter mark on page <index> differs between slice <a> and slice <b>`.
Warnings have the form `warning: overlap conflict on page <index>: keeping slice <n> copy`
or `warning: source PDF differs between <a> (sha256 <first>) and <b> (sha256 <other>)`.

## Translation

Translation metadata requires a slice (`series` present):

```json
{"protocol":1,"id":"translation","method":"PUT","path":"/api/translation","body":{
  "source_language":"es",
  "target_language":"en",
  "source_bundle":"book-slice-01.S2E",
  "status":"in_progress"
}}
```

`status` is `in_progress` or `complete`; both languages are BCP-47 tags and
must differ. The response returns `{translation, settings, series}`; it sets
`settings.language` and `series.language` to the target and persists the
project. Errors: `translation requires a slice bundle with series metadata; run s2e split first`,
`source_language must be a BCP-47 tag such as es or pt-BR`,
`target_language must be a BCP-47 tag such as es or pt-BR`,
`source_language and target_language must differ`.

For a page, write the full translated text array with `PUT /api/page/{n}/text`
(same length/order/ids/geometry/kinds), then flag blocks and status:

```json
{"protocol":1,"id":"page-tr","method":"PUT","path":"/api/page/0/translation","body":{
  "status":"translated",
  "blocks":[1,2,4]
}}
```

`status` is `pending`, `in_progress` or `translated`; optional `blocks` lists
`page.text` ids to mark with `{language: target, added: false}`; existing
`added: true` flags are preserved. Errors:
`translation metadata is missing; set it with PUT /api/translation first`,
`no text block <id> on this page` (also used for `absorbed` ids), and
`block <id> is a code listing and is not translatable` for code blocks.
`absorbed` blocks, code listings, formula regions and region pixels are never
translated, and `math.latex` is never generated or machine-translated. Headings
and captions translate in place with `PUT /api/page/{index}/text` (no marker),
which updates matching chapter marks and region captions. Added `<<traducción>>`
blocks stay reserved for text trapped inside images (such as diagram labels or
captions in figure pixels) and use the `add_translation` edit above; the marker
is literal and language-independent, and export emits it XML-escaped
(`&lt;&lt;traducción&gt;&gt;`).

## Settings

Read the full `settings` object from `GET /api/meta`, modify it, then send the
whole object to `PUT /api/settings`. The router validates ranges, colors, the
BCP-47 language tag and `detection_mode` (`auto`, `music` or `book`; unknown
values return `400`). Changing settings, including `detection_mode`, does not
rewrite existing page content; the new mode takes effect on the next
`POST /api/detect`, which stores the resolved concrete `music` or `book` value.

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
