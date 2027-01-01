# Agent access over MCP

`score2ebook` ships a local Model Context Protocol (MCP) server as part of
`s2e` and of the `s2eUI` desktop app. It is a stdio bridge: your MCP client
spawns it, and it discovers live `s2e` sessions on this machine and attaches to
the one you are looking at over loopback HTTP. The server does not host the
document — the GUI or CLI session remains the single source of truth — and it
never uses the network beyond `127.0.0.1`.

The inspector in the app shows the exact command and port for the active
instance. Setup of the client configuration is done once in the client, not in
the app: there is no install button or installer subcommand inside `s2e`.

## Quick start

1. Open a project in `s2eUI` or start a live CLI session such as
   `s2e api --source book.S2E --mode jsonl --open`.
2. Add `s2e` as a local stdio MCP server in your client using the path to
   either the CLI (`s2e mcp`) or the desktop app executable (see
   [Command paths](#command-paths)).
3. In the app inspector, open **Settings → Agent connection**, copy the
   `/s2e:connect <port>` command, and paste it into the agent chat (or ask the
   agent to call the `connect` tool with that port, or call `sessions_list`
   first if several windows are open).

The connection works in both directions: an agent can start a live session and
then call `sessions_list` / `connect` to reach it, or the user can open the
project first and the agent attaches to the running `s2eUI` instance.

## What the server exposes

Tools are declared unprefixed in MCP; clients often namespace them with the
server name (for example `s2e_connect` in OpenCode).

| Tool | Purpose |
| --- | --- |
| `sessions_list` | List live s2e sessions on this machine (port, URL, kind, source). |
| `connect` | Attach to a live session by localhost `port` and return a project summary. |
| `get_meta` | Read pages, review counts, presence, progress, settings (including `detection_mode`), paths, `series` and `translation` metadata. |
| `get_review` | Read the review queue and its findings. |
| `get_page` | Read one zero-based page and report agent presence on it. |
| `update_text` | Replace a page's full text array. |
| `update_regions` | Replace a page's full region array. |
| `update_flow` | Replace a page's reading-flow array. |
| `edit_page` | Apply one structural page edit (merge, split, reclassify, `add_translation`). |
| `text_box` | Recover text inside a rectangle on a page. |
| `set_review` | Set a page's review status (`pending`, `visited`, `resolved`). |
| `resolve_review` | Resolve pending review pages, optionally by finding kind. |
| `set_presence` | Report the agent's current page. |
| `save` | Save the live session's project bundle. |
| `export` | Render the live session to an EPUB/CBZ output path. |
| `split_project` | Split the live project into progressive `.S2E` slices in `out_dir`. |
| `merge_projects` | Merge slice bundles into one plain `.S2E` project. |
| `update_translation` | Set the slice's translation metadata (source/target languages, status). |
| `update_page_translation` | Set one page's translation status and mark translated text blocks. |

Page tools report agent presence before editing, and all changes go through the
live session's normal API (including its autosave and realtime updates).
`split_project` and `merge_projects` are project/file operations and do not
update page presence; `update_page_translation` reports presence first.
`split_project` takes `out_dir`, `pages_per_slice` and optional `count`,
`start_page` (zero-based physical page) and `previous`; `merge_projects` takes
`inputs`, `out` and optional `force` and `on_conflict` (`error`, `first`,
`last`). `update_translation` takes `source_language`, `target_language` and
optional `source_bundle` and `status` (`in_progress`, `complete`).

A slice carries `series` metadata in its project (`meta.series`); merging
produces a plain project with `series: null`. Translation state is exposed as
`meta.translation`, page `translation` and per-block `translation`; translated
text is written with `update_text` and flagged with `update_page_translation`.
Text trapped inside an image or crop stays there: add a normal text block with
`edit_page` using `{"op":"add_translation", ...}`, whose text starts with the
literal `<<traducción>>` marker. `absorbed` blocks and region pixels are never
translated.

### Change notices before tool calls

The live session keeps a small journal of successful document and workflow
changes: page edits, review changes, settings changes, saves, exports and
detection requests, each with a short summary (for example
`page index 12: text edited`). View-state (page navigation/preview mode) and
agent presence/status updates are not journaled, so browsing or agent activity
does not block tool calls. Requests are attributed through the optional
`X-S2E-Client` header: the browser app sends `user`, each MCP bridge uses
`mcp-<pid>`, and `s2e api` uses `api`.

`GET /api/changes?since=<seq>` returns entries newer than `seq`, excluding the
caller's own client, plus `latest` and `truncated` (true after the bounded
256-entry journal drops older entries). A query without `since` returns the
current `latest` with no entries.

`connect` initializes the MCP cursor to the session's current `latest`. Before
every connected tool call (`get_meta`, `get_page`, mutations, `save`, `export`,
etc.), the bridge checks the journal. If a user or another client changed the
session, the tool does **not** execute and returns a short notice instead:

```text
Something changed in the s2e session:
- page index 12: text edited
- project saved
Re-read the affected state before retrying your tool call.
```

The cursor advances with the notice; re-read the affected state and retry the
tool call. Changes made by the same MCP bridge are not announced back to it.
`sessions_list` and `connect` do not perform this pre-check.

### Agent presence and badge

`connect` marks the agent connected with status `idle` (`page: null` until the
agent reads or edits a page). The browser app shows the agent badge immediately:
`Agent · connected` before a page is known, then `Agent · p. N`, plus
`· same page` when the user is on the same page. Badge colors follow the agent
status: blue `idle`, warning `working` while a mutation request is in flight,
and danger `error` after a failed request (a later successful request clears it).
Closing stdin disconnects the agent and removes its presence; a dead MCP owner
process is also ignored so a stale badge does not remain. Switching `connect`
to another port disconnects the previous session first.

The server also exposes:

- the `connect` prompt, which OpenCode turns into `/s2e:connect <port>` (server
  name `s2e` plus prompt name `connect`); other clients can fetch the same
  prompt through `prompts/get` or simply call the `connect` tool;
- the embedded s2e skills through the `io.modelcontextprotocol/skills`
  extension, so clients that support MCP skills can discover them as
  `s2e:score2ebook`, `s2e:score2ebook-collab`, `s2e:score2ebook-quality-review`,
  `s2e:score2ebook-text-review`, `s2e:score2ebook-visual-review`,
  `s2e:score2ebook-slices`, `s2e:score2ebook-merge`,
  `s2e:score2ebook-translate` and `s2e:score2ebook-book`. Their files are served
  as `skill://<skill-name>/...` resources.

Book mode (`settings.detection_mode`: `auto`, `music` or `book`) handles prose
and technical books. Detection produces three element groups: Text (headings,
prose, lists, captions and `Code` listings), legible regions (`Formula` image
crops with no generated LaTeX), and Figures (with captions and absorbed labels),
plus per-page `text_repair` audit records. Code and formulas are never
translated, and `<<traducción>>` stays only for text trapped inside images.
Structural edits in book mode keep each figure/formula's owned text and never
release a kept formula's absorbed glyphs. Load `score2ebook-book` for the book
workflow.

Clients without MCP skills support can keep using the existing installer as a
fallback: `s2e --get-skills` writes the same portable skill files to
`.agents/skills` or the global OpenCode skills directory, including
`score2ebook-slices`, `score2ebook-merge`, `score2ebook-translate` and
`score2ebook-book`. If you previously installed the s2e skills into
`~/.config/opencode/skills` and now use the MCP server, those skill folders can
be removed safely.

## Command paths

The MCP entrypoint is the same in both binaries:

- **Standalone CLI:** `s2e mcp` (or the absolute path
  `/path/to/s2e mcp`). The Linux/macOS CLI archive and the Windows CLI zip
  contain `s2e` (keep `tesseract/` next to it on Windows as usual).
- **macOS app:**
  `/Applications/s2eUI.app/Contents/MacOS/s2e-app mcp`
- **Windows app:**
  `C:\path\to\s2eUI\s2eUI.exe mcp` in the portable zip (keep `tesseract/`
  next to the executable), or the installed `s2eUI.exe` path.
- **Linux app packages:** the installed app executable invoked with the `mcp`
  argument (for example `/usr/bin/s2e-app mcp` from the `.deb`). The CLI
  tarball is another option if you want the binary on `PATH`.

Use absolute paths in client configuration, since MCP clients may launch the
command from a different working directory.

## Client setup

The examples below use the CLI path; substitute the desktop app executable
from [Command paths](#command-paths) if you only installed the app.

### OpenCode V2

CLI:

```bash
opencode mcp add s2e --global -- /absolute/path/to/s2e mcp
```

Or add the server to your `opencode.jsonc` under `mcp.servers`:

```jsonc
{
  "mcp": {
    "servers": {
      "s2e": {
        "type": "local",
        "command": ["/absolute/path/to/s2e", "mcp"]
        // Add "protocol": "legacy" only if your OpenCode build or setup
        // needs the legacy initialize handshake instead of the 2026-07-28
        // discovery probe (for example if startup stalls on discovery).
      }
    }
  }
}
```

OpenCode exposes the prompt as `/s2e:connect <port>` and namespaced tools as
`s2e_<tool>`. With the MCP server connected, its MCP skills appear under
`s2e:`, so the global skill folders installed by `s2e --get-skills` are no
longer needed.

If your OpenCode version does not yet use modern `server/discover`, or the
discovery probe adds an unwanted startup delay, add `"protocol": "legacy"` to
the `s2e` server entry; `s2e mcp` supports both the modern and legacy
handshakes.

### Claude Code

```bash
claude mcp add s2e -- /absolute/path/to/s2e mcp
# Optional: make it available in all projects
claude mcp add s2e -s user -- /absolute/path/to/s2e mcp
claude mcp list
```

Or in an `.mcp.json` / Claude configuration file:

```json
{
  "mcpServers": {
    "s2e": {
      "type": "stdio",
      "command": "/absolute/path/to/s2e",
      "args": ["mcp"]
    }
  }
}
```

Ask the agent to call `sessions_list` and then `connect` with the port shown in
the app inspector, or invoke the `connect` prompt if your client exposes MCP
prompts.

### Codex

```bash
codex mcp add s2e -- /absolute/path/to/s2e mcp
```

Or in `~/.codex/config.toml`:

```toml
[mcp_servers.s2e]
command = "/absolute/path/to/s2e"
args = ["mcp"]
```

Use `sessions_list` followed by `connect` with the inspector port.

### Generic MCP stdio client

Point any MCP client that supports local stdio servers at the command; a common
JSON shape is:

```json
{
  "mcpServers": {
    "s2e": {
      "transport": "stdio",
      "command": "/absolute/path/to/s2e",
      "args": ["mcp"],
      "env": {}
    }
  }
}
```

The server speaks newline-delimited JSON-RPC 2.0 on stdin/stdout and implements
both the `2026-07-28` discovery protocol (`server/discover`) and the legacy
`initialize` handshake. Stdout carries protocol messages only; diagnostics go
to stderr.

## Usage and troubleshooting

- **`sessions_list` is empty:** open a project in `s2eUI` or start a live CLI
  session (`s2e api --source ... --mode jsonl --open`, `s2e edit`, etc.) first.
  The session must still be running and listening on loopback.
- **Several windows are open:** the port selects the instance. Copy the current
  port from **Settings → Agent connection** in the window you want, then call
  `connect` with that port (OpenCode: `/s2e:connect <port>`). A failed `connect`
  leaves any existing connection unchanged.
- **Connection or edit errors:** tool errors include the HTTP status and the
  live session's message. If a port is dead or belongs to a non-editable
  session, `connect` reports it without attaching.
- **A tool returned “Something changed” instead of its normal result:** the
  agent or user changed the live session since your last call. Re-read meta or
  the affected page, account for the change, and call the tool again.
- **MCP skills do not appear:** your client may not implement the
  `io.modelcontextprotocol/skills` extension yet. Use the fallback
  `s2e --get-skills` installer and reload the client's skills.
- **Security boundary:** the MCP bridge and live session only talk over
  `127.0.0.1`. There is no remote transport, authentication or external network
  access.
