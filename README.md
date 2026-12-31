# score2ebook

Turns a music-theory or technical/prose PDF, vector or scanned, into a
reflowable EPUB 3 that reads on a small screen instead of a page you pan and
zoom.

Built for a 6" e-ink reader and for the kind of book this project was written
against: technical books where text and graphics compete for density on every
page. A paragraph of prose beside a staff system, a chord chart between two
paragraphs, a caption welded to a figure. That is where conversion normally
breaks, so the page is read twice: **text stays text, and anything that hangs
off a staff stays inside an image.**

What it does:

- **Reads the page.** Each page is classified as vector or scanned, split into
  column bands, and its staves are grouped into systems, so prose can be
  separated from the notation and figures around it.
- **Crops each system.** Every musical system becomes its own grayscale image,
  tight enough to read on a 6" screen, with chord symbols, lyrics, dynamics,
  fingerings and note names kept inside it. The prose keeps reading order.
- **Flags what it is unsure about.** Possible figures, crops that clip text,
  missing drop caps, text the OCR or the font could not read: detection marks the
  page, and the editor turns those marks into a review queue that names each
  problem, puts the pages that may have lost content first, and clears one kind
  of problem at a time.
- **Lets you fix it at the source.** Drag and resize region boxes; flip a
  region between score and figure or turn it back into text; mark a drawing as
  a figure (the text it covers is absorbed); draw a box over text to group it
  into one block or split a block at the box, with a deeper OCR pass on scans;
  edit the recognised text; reorder the page flow — with undo and redo over
  every one of those edits. Export rebuilds from those decisions and never
  detects again.
- **Previews the result.** 6", 7" and 10" viewports, portrait or landscape,
  fitted or at the device's real size, next to the source page they came from.
- **Handles prose and technical books too.** Detection resolves a PDF as `music`
  or `book` (or takes `--mode book`): headings and code listings become text,
  figures and formulas become image regions, and missing spaces or broken
  ligatures are repaired with a per-page audit record. See **Book mode** below.

The output is EPUB 3 (primary) and CBZ: 8-bit grayscale PNG at 1400 px target
width, with colour opt-in (`srgb`, `kaleido3`). The package declares the book's
language, and every crop carries alt text — its caption when it has one. Nothing
touches the network at runtime; OCR is local Tesseract.

The CLI, the editor and the project bundles are described below.

## Why

Music-theory books ship as PDFs whose notation cannot survive text extraction:
born-digital books draw notation with a music font, so the text layer is
private-use garbage; scanned books carry notation as pixels behind a bad OCR
layer. Existing converters either give you a fixed-layout PDF again or drop the
music.

## The rule this project is built around

**Content belongs to the image by context, not by type.** Chord symbols, lyrics,
dynamics, rehearsal marks, fingerings and note names live inside the staff crop.
Only surrounding prose (and the "Ejemplo 3-31" caption) stays as text.

<details>
<summary><strong>Status</strong></summary>

Born-digital books work end to end: page classification, column bands, staff
and system detection, per-system crops, text in reading order, EPUB 3 and CBZ.
A 537-page book converts in about a minute, including OCR on its scanned pages.
Scanned books take the same path after a deskew and margin mask, with Tesseract
Spanish supplying the text. Detection also records page-level findings (possible
figures, crops that clip text, missing drop caps, text neither the font nor the
OCR could read); the editor turns them into a review queue and lets a page be
corrected in place, with undo, and the page flow can be reordered by hand.

```bash
cargo run --release -p s2e -- convert book.pdf \
  --out book.epub --format both --report report.json
```

Always convert with `--release`: the pixel loops are roughly 20× slower in a
debug build (22 minutes instead of 40 seconds for that book).

Options: `--format epub|cbz|both`, `--dpi N` (native render dpi for crops),
`--pages <spec>` (only these physical pages, e.g. `1-10` or `12,40,45-48`),
`--project <bundle.S2E>` (write or reuse the detection decisions as a bundle),
`--reuse`,
`--report <json>` (pages, regions, absorbed blocks, flags),
`--mode auto|music|book` (detection mode for PDF input; `auto` resolves to
`book` when no plausible staff system is found, otherwise `music`; resolved mode
is stored in `settings.detection_mode`; not used with a `.S2E` bundle),
`--color-mode grayscale|srgb|kaleido3` (default grayscale; `srgb` for tablets,
`kaleido3` pre-compensates saturation and contrast for a colour e-ink panel).

`convert` also accepts a `.S2E` bundle instead of a PDF. It reuses the stored
pages and decisions, so it never re-detects:

```bash
cargo run --release -p s2e -- convert book.S2E --out book.epub
```

`--pages`, `--project` and `--mode` do not apply to a bundle: the bundle already
carries its decisions.

</details>

<details>
<summary><strong>Book mode (prose and technical books)</strong></summary>

Detection resolves a mode for the selected pages: `--mode auto` (the default)
probes up to 32 pages and chooses `music` when plausible staff systems with
notehead, barline or music-font evidence are found, otherwise `book`. An
explicit `--mode music` or `--mode book` wins. The resolved concrete mode is
stored in `settings.detection_mode` in the project and `GET /api/meta`, copied
to every slice, and shown in the editor; `--mode` is rejected on `.S2E` input
with `--mode is not used with a .S2E bundle`.

```bash
s2e convert book.pdf --out book.epub --mode auto|book
s2e bundle book.pdf --out book.S2E --mode book
s2e api --source book.pdf --mode book --transport jsonl
s2e split book.pdf --out-dir slices --pages-per-slice 60 --mode book
```

Book mode separates each page into three element groups:

1. **Text** — `Heading`, prose, list items, notes, footnotes, `Caption` blocks
   and `Code` listings. Headings come from block style and chapter, section and
   numbered-title patterns; they drive `doc.chapters` and slice
   `trailing_section` titles instead of repeated running headers. `Code` blocks
   preserve line breaks and indentation and render as `<pre>` in EPUB and
   preview; they are never repaired or translated.
2. **Legible regions** — `Formula` image crops for display and inline
   mathematics on vector pages. Pixels are cropped from the source PDF like
   score regions; extracted glyphs stay in `absorbed`, never in `page.text`.
   `region.math` records `{display, latex}`; `latex` stays `null` (no LaTeX is
   generated), and formulas are never translated. Display candidates need math
   font, symbol density or several math tokens (a lone operator in prose or a
   heading is not enough), stacked fractions keep their numerator and equation
   number, and formulas inside a figure belong to the figure. Numbered code
   listings keep their line numbers inside the `Code` block.
3. **Figures** — diagrams, photos and illustrations promoted from the existing
   figure candidates after table, code and background-panel guards. Diagram
   labels are absorbed, a neighbouring `Caption` block stays in `page.text` and
   is copied to `region.caption`, and rejected candidates remain review findings
   with a reason. Captions and `Code` never count as text-panel evidence, and
   short diagram labels overlapping the candidate edge expand the figure.

Text repair runs only in book mode after blocks are built and before heading
classification: missing spaces after punctuation and broken `ff`/`fi`/`fl`
ligatures are fixed on prose-like blocks (never code, formula or absorbed
words), recorded per page in `page.text_repair` with the block id, original
text, repaired text and rules. It is idempotent and never changes the source PDF
bytes.

Settings travel through save, split and merge: `PUT /api/settings` accepts
`detection_mode`, changing it does not rewrite pages, and `POST /api/detect`
uses the stored value and stores the resolved `music` or `book` result. Old
projects load with `detection_mode: auto`, `math: null` and `text_repair: null`.
Translation keeps headings as headings and captions as captions, syncs chapter
marks and region captions, and rejects code block ids with
`block <id> is a code listing and is not translatable`; `<<traducción>>` stays
only for text trapped inside images.

</details>

## Downloads

Every release publishes, per platform:

| Artefact | What it is |
| --- | --- |
| `s2e-macos-{arm64,x86_64}-<version>-app.zip` | the macOS app, with `START-HERE.txt` |
| `s2e-macos-{arm64,x86_64}-<version>.tar.gz` | the macOS CLI |
| `s2e-linux-x86_64-<version>.tar.gz` | the Linux CLI |
| `s2eUI_<version>_amd64.deb`, `s2eUI_<version>_amd64.AppImage` | the Linux app |
| `s2e-windows-x86_64-<version>-app.zip` | the Windows app, portable |
| `s2e-windows-x86_64-<version>.zip` | the Windows CLI |
| `s2eUI_<version>_x64-setup.exe` | the Windows installer |

The macOS builds are signed ad-hoc, not notarised, so macOS blocks a downloaded
copy before it starts: no window appears and the app looks hung, and neither
double-clicking nor Control-click → **Open** helps on macOS 15 and later. Remove
the quarantine attribute *before* the first launch:

```bash
xattr -dr com.apple.quarantine /Applications/s2eUI.app
```

If the app was already opened once and hung, delete it, unzip the archive again
and run the command before opening it. `START-HERE.txt` inside the zip repeats
this. The CLI in the `.tar.gz` needs the same command on the extracted binary.

The Windows builds are unsigned, so SmartScreen blocks the `.exe` download of a
file it has not seen often. That is why the app is published as a zip, and why
the portable build is the recommended download: unblock the archive before
extracting it (right-click the `.zip` → **Properties** → **Unblock** → apply),
extract the whole folder, and run `s2eUI.exe` from there, keeping `tesseract/`
next to it. If Windows still says "Windows protected your PC", click **More
info** then **Run anyway**. `START-HERE.txt` inside the zip repeats this.

<details>
<summary><strong>Preview</strong></summary>

`s2e preview` serves a local, read-only page with the PDF page on the left and
the EPUB content it produced on the right, scrolled to that page. Device
buttons switch between 6", 7" and 10" viewports, portrait or landscape. The
result opens fitted to the pane and the badge reports its share of the real size;
the expand button switches to the device's real size, computed from the display's
physical size read by the local server, and an oversized frame scrolls instead of
shrinking. If the system cannot report the display, the badge says the size is
estimated at 96 dpi. The preview re-measures when the window moves to another
display or the zoom changes.

```bash
cargo run --release -p s2e -- preview book.pdf --pages 100-125
cargo run --release -p s2e -- preview book.S2E
```

It prints the URL and waits; the browser is not opened for you. Both preview
and edit have a theme switch: **Auto** follows the system by default, and the
choice is remembered across preview, edit and `s2eUI`. The moon button next to
the font size themes only the result pane (dark paper with light text) and is
remembered too. The last page and the view preferences (position, 6"/7"/10",
portrait/landscape, fit, preview/edit mode, reading font and reading theme) are
remembered across sessions; the desktop keeps them in `recent.json` next to
`settings.json`, and the web client in its own `localStorage`.

</details>

<details>
<summary><strong>Editor (tools, shortcuts and project files)</strong></summary>

`s2e preview` and `s2e edit` share one layout: the PDF page fitted on the left
and the EPUB result on the right, read-only for content, at 6"/7"/10" in
portrait or landscape. Edit mode adds draggable and resizable region boxes,
**Select**, **Add score**, **Add figure** and **Recover text** tools in the
header (`A`, `S`, `D`, `F`), text and absorbed-block overlays, undo and redo, a
collapsible inspector with **Text**, **Review** and **Settings**, and Export;
the right column never accepts box or text edits (in edit mode its blocks can be
dragged to reorder the page flow). A new region grows from the press point in
any direction, and the add tools stay active so several can be drawn in a row.

The recover-text tool groups every block its box covers into one and splits the
blocks the box cuts, re-reading what it touches (the PDF words on vector pages,
a deeper OCR pass on scans). The selection panel turns a region into a figure or
back into a score, turns a region back into text, makes a text block a figure
that owns it, and changes a block's kind; a short click on a kind label in
**Page flow** opens the same menu, while dragging it still reorders. Undo and
redo cover every edit and review change. The header shows the pending-review
count; clicking it opens Review. Every region, text, review-status and flow
change is marked unsaved; the disk button writes the `.S2E` (the browser
downloads it), and reopening the same bundle keeps the work. Export builds from
those decisions. View changes are not project edits: the page, size,
orientation, fit, preview/edit mode and reading theme are saved immediately and
never mark the project unsaved.

In the desktop app, closing the window with unsaved changes offers **Save and
close**, **Close without saving** and **Cancel**; a clean session closes at
once.

### Keyboard

Tools, pages and views work with the inspector closed. Command and Control are
interchangeable except on the tab shortcuts, which are Control-only because
`Cmd+Q` and `Cmd+W` belong to the system.

| Key | Action |
| --- | --- |
| `A` / `S` / `D` / `F` | select · add a score region · add a figure · recover text |
| `Delete` / `Backspace` | turn the selected region into text |
| `U` / `R`, `Cmd/Ctrl+Z` / `Shift Cmd/Ctrl+Z`, `Ctrl+Y` | undo · redo |
| `I` / `E` | toggle the inspector · toggle preview and edit |
| `Esc` | close a menu or leave the field, then the inspector; with it closed, leave edit mode |
| `Ctrl+Q` / `Ctrl+W` / `Ctrl+E` | Text · Review · Settings tab |
| `←` / `→` | previous / next page |
| `↑` / `↓` | forward / back ten pages |
| `G` | focus the page number and select it |
| `N` / `P` | next / previous page with pending findings |
| `Cmd/Ctrl+Enter` | resolve the page and go to the next finding |
| `Cmd/Ctrl+S` | save; `Shift` makes it save a copy into a new bundle |
| `Cmd/Ctrl+Shift+E` | export |

```bash
cargo run --release -p s2e -- edit book.pdf --pages 100-110
cargo run --release -p s2e -- edit book.S2E
```

The start screen lists the last eight documents and projects; clicking one
opens it, and the file dialog starts in the last directory used. Opening a PDF
now returns at once: a worker detects the book in the background
and publishes each page as it finishes. A spinner at the top of the right pane
shows `Detecting 37 / 315`; pages open as they arrive, and the inspector is
read-only until the last page. Chapters, front matter and the review queue fill
in when detection ends; export is disabled until then. Opening a `.S2E` bundle
skips this because its decisions already exist.

The server prints one URL. `/` is the read-only preview and `/edit` is the
editor; both share the layout, and both have the mode, save and export buttons
in the header. The sidebar repeats the mode switch next to its close button.
The current page and inspector tab live in the URL (`?page=10&insTab=settings`),
so a refresh or a mode switch lands where you were. The inspector is available
in the preview too, read-only: it shows what detection kept and absorbed and the
project settings it used. **Review** is edit-mode only; the preview keeps the
badge hidden.
Settings also carries the text style: line height plus one entry per role
(heading, subheading, note, footnote, caption) with size, bold, italic, an
optional divider and a colour. A separate divider block sets the rule width,
thickness and colour. Everything is written into the EPUB stylesheet. **Document
language** (BCP-47, default `es`) sets `dc:language` and the XHTML `xml:lang`;
every crop carries alt text taken from its caption, with a language-aware
fallback.

**Apply settings** stays disabled until the form differs from the project, and
**Save Settings** until it differs from the stored preferences. Applying updates
the open project; saving also stores the values in `$XDG_CONFIG_HOME/score2ebook/settings.json` (usually
`~/.config/score2ebook/settings.json`), so the next project and later CLI runs
start from them. `SCORE2EBOOK_CONFIG_DIR` overrides that directory.

In edit mode the inspector is the third view of the page: hovering a text block
highlights it in the PDF, the inspector and the EPUB result, and clicking one
opens the inspector, scrolls to the block and puts the caret in its text. Crops
and figures link through their inspector rows: hovering the row, the PDF box or
the result image lights the other two, and clicking an image in the result
selects its box in the PDF. The result pane hides its scrollbar.

**Review** lists only the pages detection flagged, in page order, with three
states: pending (red), visited (yellow) and resolved (green). Each finding names
its kind and detail next to a severity dot, and the queue can be filtered to one
kind; **Resolve N** marks every pending page the filter shows resolved, one
history entry per page. A row opens its page and closes the inspector; its check
resolves the page in place. The split control between the panes resolves the
current page and jumps to the next pending one (check), or jumps to the next
pending one when the page needs no review (arrow); its ring carries the page
state. While the current page has findings, a panel at the bottom of the left
pane repeats them; it fades to a tenth of its opacity while the pointer is on or
near it, so the page below stays readable and clickable. Export never blocks on
pending pages: it counts them and keeps going.

A page can also be reordered by hand. In the result pane, hold a text block, a
system or a figure until the card lifts, then drop it between two others; in the
inspector, drag the kind label of any row in **Page flow**. Both surfaces write
the same persisted flow, and Export uses it. The caption above a figure moves
with it. Releasing without changing the position leaves the order intact.

The first run detects the book and opens the editor without creating a project.
**Save project** writes a single `.S2E` with the source PDF and the decisions
inside; the browser downloads that same bundle. `s2e convert --project
book.S2E` writes the bundle too. Nothing creates a JSON sidecar. Once saved,
every box edit, review status and page flow belongs to the project, and Export
never re-detects. `Auto`, `Edited` and `Manual` regions are kept apart in the
project. Settings (target width, crop dpi, screen height) live in the project;
`Re-detect` discards manual edits and review state with a warning.

A project can also be one portable file: `book.S2E` is a ZIP with
`manifest.json`, the source `source.pdf` and `project.json`. The native project
carries detection and document decisions; view preferences live in the app
config (`recent.json`), not in the bundle. `s2e edit`, `s2e preview`,
`s2e convert` and `s2eUI` accept it wherever they accept a PDF. Edits keep
autosaving the extracted working copy; the disk button (with a dot when there
are unsaved bundle changes) rewrites the ZIP, and Export writes it too.

Project files are always `.S2E`; `--project` must end in `.s2e` and no JSON
sidecar is ever written. `s2e edit book.pdf --project book.S2E` opens an
existing bundle, and `s2e convert book.pdf --project book.S2E` writes one.

Pack a PDF without opening the editor:

```bash
s2e bundle book.pdf --out book.S2E
```

It detects the pages and writes the bundle. `--project old.json` is only for
migrating a project JSON from an older version; the JSON is read, never written.
`--out` must end in `.s2e`.

The desktop version is `s2eUI`; see Distributables.

</details>

<details>
<summary><strong>Slices (tomos), merge and translation</strong></summary>

Long books can be split into progressive `.S2E` slices that carry a `series`
record in `project.json` (source PDF SHA-256/size/pages, 1-based slice index and
total, zero-based page range, overlap and trailing section):

```bash
s2e split book.pdf --out-dir slices --pages-per-slice 100
s2e split book.S2E --out-dir slices --pages-per-slice 100 --count 1
s2e split book.S2E --out-dir slices --pages-per-slice 100 \
  --previous slices/book-slice-01.S2E
s2e merge slices/book-slice-*.S2E --out book.merged.S2E
s2e merge slices/book-slice-*.S2E --out book.S2E --on-conflict first
```

- `split` writes `<stem>-slice-NN.S2E` files, keeping every page's physical
  zero-based index, text, regions, absorbed blocks, flow, findings, review and
  translation state, plus `settings.detection_mode`. CLI page flags and printed
  ranges are 1-based; model/JSON ranges are zero-based.
- `split` accepts `--mode auto|music|book` for PDF input and rejects it on
  `.S2E` bundles with `--mode is not used with a .S2E bundle`. Book cuts and
  `trailing_section.title` come from `Heading` blocks on the trailing page
  (multiple headings joined with ` — `), never from repeated running headers.
- Cuts prefer chapter/section starts and fall back to heading blocks. When a
  slice ends inside a section, `trailing_section.incomplete` is true and
  `overlap_next` records the pages the next slice must repeat from that section
  start; continue with `--previous` (or `--start-page`). A one-slice split is
  still a series slice (`index: 1`, `total: 1`). Slices cannot be split again.
- `merge` sorts slices by index, deduplicates identical overlapping pages,
  requires matching series/language/translation state and checks every slice's
  source PDF SHA-256. Divergent overlap pages fail by default; choose
  `--on-conflict first|last` after inspecting them. A source PDF mismatch warns
  and fails unless `--force` is passed, which keeps the first slice's PDF.
  Output is a plain project with `series: null`.
- Translation works on one slice at a time into a sibling `.S2E` with the same
  `series.id` and unchanged `source.pdf`: `PUT /api/translation` sets source and
  target BCP-47 languages and status; existing text blocks are rewritten with
  `PUT /api/page/{n}/text` and flagged with `PUT /api/page/{n}/translation`.
  Text trapped inside an image or crop stays in the image; a caption or label
  that exists only there gets an added normal text block via
  `POST /api/page/{n}/edit` with `{"op":"add_translation", ...}` starting with
  the literal `<<traducción>>` marker and placed outside every region rectangle.
  `absorbed` blocks and region pixels are never changed. In book projects
  headings and captions translate in place and update matching chapter marks and
  region captions, while code block ids are rejected with
  `block <id> is a code listing and is not translatable` and formula regions are
  never translated.

The embedded skills cover the same workflows: `score2ebook-slices`,
`score2ebook-merge`, `score2ebook-translate` and `score2ebook-book` are
installed by `s2e --get-skills` and served over MCP alongside `score2ebook`.

</details>

<details>
<summary><strong>Headless CLI API and agents</strong></summary>

`s2e api` opens the same editor session as `s2e edit` and exposes every
document operation: metadata (including `settings.detection_mode`, `series` and
`translation`), page inspection (including `text_repair` and region `math`),
images and crops, region/text/flow edits, structural edits including
`add_translation`, text recovery, review state, undo/redo, settings, split and
merge, translation routes, save, re-detect and export. For PDF input it accepts
`--mode auto|music|book`; `--mode jsonl|repl` stays the compatible transport
spelling, and `--transport jsonl|repl` disambiguates when both are needed.
`PUT /api/settings` accepts `detection_mode` without rewriting pages, and
`POST /api/detect` stores the resolved concrete mode.

One-shot request:

```bash
s2e api --source book.S2E --method GET --path /api/meta
s2e api --source book.S2E --method POST --path /api/export \
  --body '{"output":"book.epub"}'
```

Long-lived JSON-lines session for agents and pipelines:

```bash
s2e api --source book.S2E --mode jsonl
```

Each stdin line is a versioned JSON request; each stdout line is its JSON
response. Detection progress goes to stderr, so stdout stays machine-clean.
Binary responses are base64 with `encoding: "base64"`. Request errors return
`ok: false` and do not end the session. Page indices are zero-based.

Human REPL:

```bash
s2e api --source book.S2E --mode repl
```

The REPL has aliases such as `meta`, `page 0`, `review`, `save book.S2E` and
`export book.epub`, plus `request <METHOD> <PATH> [JSON]` for every router call.
Use one JSONL or REPL session for an edit → save → export workflow; one-shot
commands open a fresh session each time.

Interactive `s2e api` sessions (`jsonl` and `repl`) also serve the browser
editor on loopback and register themselves while alive. Open it immediately
with `--open`, or at any later point from another terminal:

```bash
s2e api --source book.S2E --mode jsonl --open
s2e open             # newest live session (edit, api, preview, launcher, desktop)
s2e open --list      # kind, pid, port, source, url
s2e open --print     # print the selected URL
s2e open --port 8765 # select a specific live session
```

Both sides share one live session: edits and saves are the same document, the
browser refreshes when the other side changes the current page, and the agent's
page is shown as an `Agent · p. N` chip with a jump action while the user
navigates independently. Agents report their page with `PUT /api/presence`.

The portable agent instructions live in
[`.agents/skills/score2ebook/SKILL.md`](.agents/skills/score2ebook/SKILL.md), with
the complete protocol and route reference in
[`references/api.md`](.agents/skills/score2ebook/references/api.md).

For Model Context Protocol clients, `s2e mcp` (and the desktop app's `mcp`
argument) attaches agents to live sessions, serves the `connect` prompt and
exposes the portable skills over MCP. See [docs/mcp.md](docs/mcp.md) for client
setup examples and the inspector's `/s2e:connect <port>` workflow.

</details>

<details>
<summary><strong>Working with Agents</strong></summary>

The native `s2e` CLI and `s2eUI` desktop app include a local Model Context
Protocol server over stdio. It discovers live sessions on this machine, attaches
to one started from the app or CLI, and exposes the editor operations as typed
tools instead of shelling out to the API.

1. Open a project in `s2eUI` or start a live CLI session (`s2e api --source
   book.S2E --mode jsonl --open`).
2. Copy `/s2e:connect <port>` from **Settings → Agent connection** in the
   inspector and paste it into the agent chat (or call the `connect` tool with
   that port).
3. Configure your MCP client once with `s2e mcp` or the desktop app executable
   with the `mcp` argument; setup examples for OpenCode, Claude Code, Codex and
   generic clients are in [docs/mcp.md](docs/mcp.md).

What the agent integration provides:

- **Tools:** session discovery/connect, metadata and page reads, text, region,
  flow, structural and text-recovery edits, review actions, presence, save,
  export, and slice/merge/translation tools (`split_project`, `merge_projects`,
  `update_translation`, `update_page_translation`).
- **Skills over MCP:** the portable skills (`score2ebook`, `score2ebook-book`,
  `score2ebook-collab`, `score2ebook-quality-review`,
  `score2ebook-text-review`, `score2ebook-visual-review`,
  `score2ebook-slices`, `score2ebook-merge`, `score2ebook-translate`) are served
  through the `io.modelcontextprotocol/skills` extension; `s2e --get-skills`
  remains the fallback for clients without MCP skills support.
- **Live collaboration:** before every connected tool call the bridge checks for
  unseen document changes from the user or another client and returns a short
  change notice instead of executing stale work. The app shows the agent badge
  with its page, `idle` / `working` / `error` status colors and a same-page
  marker.
- **Native only:** the MCP bridge is distributed with the native CLI and desktop
  app. It talks to their loopback live sessions; the static browser build hosted
  on Railway has no local session server and is outside this scope.

See [docs/mcp.md](docs/mcp.md) for client configuration, change-notice behavior
and troubleshooting, and [`references/api.md`](.agents/skills/score2ebook/references/api.md)
for the live HTTP/JSONL contract.

</details>

<details>
<summary><strong>Installing agent skills from the CLI</strong></summary>

The release CLI embeds its portable skill bundle. Install it into an explicit
directory:

```bash
s2e --get-skills ~/.config/opencode/skills
```

Or let the CLI choose:

```bash
s2e --get-skills
```

Inside a project — a directory with `.git` or `.agents` in its ancestry — the
command installs into `.agents/skills`. Outside a project it installs into
`$XDG_CONFIG_HOME/opencode/skills`, or `~/.config/opencode/skills` when
`XDG_CONFIG_HOME` is unset.

The installer embeds every portable skill, including the book, slice, merge and
translation skills (`score2ebook-book`, `score2ebook-slices`,
`score2ebook-merge`, `score2ebook-translate`). It is idempotent. Existing files
with different content are kept and the command exits non-zero; use `--force`
only when replacing them is intended:

```bash
s2e --get-skills ~/.config/opencode/skills --force
```

OpenCode discovers the installed `score2ebook` skill automatically.

</details>

<details>
<summary><strong>Agent quality-review skills</strong></summary>

The same installer also deploys three review skills:

- `score2ebook-quality-review` plans batches, aggregates findings, and maintains
  the review tracking files;
- `score2ebook-text-review` compares source pages with EPUB paragraphs and flags
  missing, duplicated, garbled, incomplete, or reordered text;
- `score2ebook-visual-review` checks figures, crop bounds, deskew, and the
  teaching order around scores and notes.

The text-review bundle includes a Python 3.10+ standard-library script that
extracts page-ordered paragraphs and image metadata from an EPUB:

```bash
python3 ~/.config/opencode/skills/score2ebook-text-review/scripts/epub_pages.py \
  book.epub --output epub-pages.json
```

A review defaults to `docs/s2e-review/quality-review.md` and
`docs/s2e-review/quality-review.json`. The JSON follows the bundled schema; the
Markdown file is the human-facing summary. Review is read-only until the user
approves remediation, and the orchestrator asks before every subagent dispatch.

</details>

<details>
<summary><strong>Book, slice, merge and translation skills</strong></summary>

The same installer also deploys:

- `score2ebook-book` selects `--mode auto|music|book`, inspects book headings,
  figures, formula regions, code listings and `text_repair` records, and hands
  the project to the slice and translation skills;
- `score2ebook-slices` splits a PDF or plain `.S2E` into progressive tomos via
  `s2e split` (or `POST /api/split` / `split_project`), inspects
  `trailing_section` and `overlap_next`, and continues from the trailing
  section start with `--previous` or `--count`;
- `score2ebook-merge` verifies series identity, source PDF SHA-256, language and
  translation state before running `s2e merge` (or `merge_projects`), and
  resolves divergent overlap pages explicitly with `--on-conflict first|last`;
- `score2ebook-translate` translates one slice into a sibling `.S2E` with
  coherent paragraph/section context, leaves images and `absorbed` content
  untouched, and adds `<<traducción>>` blocks for text trapped inside images.

</details>

<details>
<summary><strong>Collaborative session skill</strong></summary>

The installer also deploys `score2ebook-collab`. When the user asks to open the
session, app, or project ("abre la sesión", "abre la app", "abre el proyecto"),
the agent opens its own live session with `s2e open` (or `s2e open --port
<port>` when several are running) and never starts a second editor session. It
reports its page with `PUT /api/presence`, reads where the user is from
`meta.presence.user`, re-reads pages before editing, and avoids destructive
actions such as `/api/detect` without confirmation while the user navigates and
edits concurrently.

</details>

<details>
<summary><strong>Distributables (build from source)</strong></summary>

Two artifacts share the same engine:

- **`s2e` (CLI).** `cargo build --release -p s2e` writes
  `target/release/s2e`. `s2e --help` lists **convert**, **edit**, **gui**,
  **bundle**, **preview**, **api**, **mcp**, **split** and **merge**.
- **`s2eUI` (desktop app).** `bunx tauri build` writes `s2eUI.app` under the
  Cargo target's `release/bundle/macos/`. `s2e gui [pdf] [out]` launches it;
  the launcher looks next to the CLI and in `/Applications`. The start screen
  asks only for the document or project (PDF or `.S2E`) and an optional page
  range; empty means the whole document. The project and output locations are
  chosen the first time **Save project** or **Export** is pressed. **Save
  project** writes a single `.S2E` with the PDF and the project inside; native
  dialogs start in `~/Documents/s2eProjects` for the source and the bundle, and
  `~/Documents/s2eOutputs` for the export. A bundle carries its
  own project and pages, so the range is disabled for it.
- **Web app.** `s2e edit` without a source serves the same start screen in the
  browser, with a file input for the PDF/`.S2E`; `s2e edit book.pdf` opens the
  editor directly like the CLI. In the browser, **Save project** downloads a
  portable `.S2E` bundle and **Export** downloads the EPUB; the browser picks
  the download folder. In `s2eUI` the same buttons use native save dialogs.
- **Direct launch.** `s2eUI book.pdf book.epub` (or `s2e gui book.pdf
  book.epub`) skips the start screen and opens the editor with that output; the
  project is chosen on the first save. `s2eUI book.S2E book.epub` does the same
  for a bundle. With one path the start screen opens prefilled.

Both read and write the same project format, so a book converted with the CLI
can be edited in `s2eUI` and vice versa. The first launch on a 500-page book
waits for detection before the editor window appears.

</details>

<details>
<summary><strong>Web client (hosting)</strong></summary>

The browser client is static files: the whole conversion runs in the tab and
the server only serves `site/`. It is deployed at
<https://score2ebook.up.railway.app/>. It keeps its own view preferences and
last page in the browser's `localStorage`; it never reads the desktop config.
Build it once with the same toolchain the desktop app uses:

```bash
bun install
./scripts/build-web.sh     # wasm32 target + wasm-bindgen 0.2.129
bun web/serve.mjs 5173     # http://localhost:5173/
```

For Railway, the reasons for a Docker image are the build tools, not the
runtime: Railpack and Nixpacks do not install the `wasm32-unknown-unknown`
target or the matching `wasm-bindgen` CLI. `Dockerfile` builds the site on
Rust stable and Bun, then copies it into a Caddy image; `Caddyfile` rewrites
`/edit` to the editor page, compresses wasm and enforces revalidation
(`no-cache` + ETag).

```bash
docker build -t s2e-web .
docker run --rm -p 8080:8080 s2e-web     # http://localhost:8080/
```

`.railway/railway.ts` is the Railway IaC definition: it declares the `web`
service with the Dockerfile build, healthcheck `/`, one US-East replica and
unmanaged variables. The service needs no variables, volumes or database; it
listens on `$PORT` (8080 by default). Deploy with the Railway CLI after
linking the repository:

```bash
railway login
railway link          # pick the project and create a service
railway config apply  # reconcile the IaC definition
railway up            # builds the image and deploys
```

A service created in the dashboard stays staged until **Apply** is pressed;
`railway up` returns `404 Not Found` until that change set is applied.

</details>

<details>
<summary><strong>How it works</strong></summary>

1. Each page is classified as vector or scanned from its image coverage.
2. Column bands come from an ink profile that ignores full-width rules and staves.
3. Staff lines are found by horizontal run-lengths, grouped into five-line
   staves, then into systems; short systems merge when they fit one screen.
4. A region is the system plus the notation hanging off it, capped at one and a
   half staff heights and never crossing prose.
5. Text is clustered into lines and blocks, absorbed into regions where it is
   notation, ordered column by column, and anchored to the examples that cite it.
   Bullets become lists, taller short lines subtitles, and prose beside a system
   a note; footnotes and captions carry their own class. The first page of a
   multi-page book is the cover: it becomes one full-page image, never text.
   The editor can save an explicit page flow that overrides this order for a page.
6. Each region is cropped from a single page render, resized to 1400 px wide,
   and written as an 8-bit PNG: grayscale by default, or colour when the project
   asks for `srgb` / `kaleido3`.
7. In music mode, chapters start at large page-top lines that are all capitals or
   begin with `CAPÍTULO` / `PARTE`; short page-top running headers are dropped.
8. Detection also records page-level findings (a possible figure, a system that
   lost its regions, a crop that clips text, a missing drop cap, text neither
   the font nor the OCR could read) for the editor review queue. Export counts
   unresolved pages and never blocks.

Detection first picks the mode for the selected pages (see **Book mode**). In
book mode the staff, system and score steps are skipped: styled words become
headings, code listings and prose; missing spaces and ligatures are repaired with
a per-page audit; formulas and guarded figure candidates become image regions
with reading order and captions; and chapter marks come from headings instead of
page-top furniture.

Scanned pages estimate their skew, render the deskewed page, mask the outer
margins (spiral holes, page numbers), and run the same column/staff/region
steps; Tesseract Spanish turns the pixels into words, and a two-row band finds
staves whose lines wander by a pixel. Large photos and diagrams are detected
from the remaining ink after text and score regions are masked; shaded advice
panels and practice lists stay text.

Everything is deterministic geometry, no ML, and no network at runtime. OCR is
local Tesseract.

</details>

<details>
<summary><strong>Decisions already made</strong></summary>

- Rust, single Cargo workspace; MuPDF behind a wrapper in
  `crates/core/src/pdf.rs`.
- Per-system crops, merging short systems that fit one screen.
- Outputs: EPUB 3 (primary) and CBZ, grayscale PNG, 1400 px target width.
- A portable `.S2E` project (a ZIP with the source PDF) keeps the decisions, so
  re-export never re-detects.
- Detection is automatic; the editor records page findings for a manual review
  queue, and the page flow can be reordered by hand.
- Detection mode is explicit and persisted (`auto`, `music`, `book`); book mode
  keeps formulas and figures as image regions, headings and code as text, and
  records text repairs without modifying the PDF.

</details>

<details>
<summary><strong>Limitations</strong></summary>

- OCR quality follows the scan: low-contrast pages and text inside halftone
  boxes lose words. The bundled model is `tessdata_fast`; `tessdata_best` can
  still be used from source as a small upgrade.
- Very narrow systems on a 150 dpi scan stop short of the 1400 px target: the
  crop is capped at 2× its native width.
- Some low-contrast systems are still missed; the staff detector is tuned to the
  current two books.
- Scanned figure detection is conservative: complex panels or unusual diagrams
  may still need manual review.
- No OMR, MusicXML, playback or transposition: the crops are pictures.
- Book mode is deterministic geometry: formulas are detected only on vector
  pages and stay images (no LaTeX generation), ruled tables stay text instead of
  becoming regions, and inline bold/italic styling is not preserved in the EPUB.
- Windows ARM64 is not released: there is no prebuilt Tesseract for that
  target, so only x86_64 Windows is published.
- macOS builds are ad-hoc signed, not notarised. A downloaded copy is blocked
  before it starts, so remove the quarantine attribute before the first launch:
  `xattr -dr com.apple.quarantine /Applications/s2eUI.app`. See
  [Downloads](#downloads).
- Windows builds are unsigned. SmartScreen warns on launch, and Smart App
  Control, when enabled, refuses to run them at all. See [Downloads](#downloads).

</details>

<details>
<summary><strong>Prerequisites</strong></summary>

- Rust (stable). MuPDF is built from source by the `mupdf` crate; the first build
  takes a few minutes.
- Bun and the Tauri prerequisites (Xcode command line tools on macOS) for the
  desktop app; run `bun install` once.
- Scanned books need OCR. Released builds bundle Tesseract 5.5.3 and the
  Spanish model, so nothing has to be installed. Running from source uses the
  system `tesseract` if present, or `cargo run -p xtask -- fetch-ocr` with
  `S2E_TESSERACT` and `S2E_TESSDATA` pointing at the downloaded copy; the app
  finds a bundled copy automatically.

</details>

<details>
<summary><strong>Tests</strong></summary>

```bash
cargo test --workspace
```

Test fixtures are synthetic PDFs generated by `crates/testkit`.

</details>

<details>
<summary><strong>Versioning and releases (for maintainers)</strong></summary>

The inspector footer shows the version the build was made at
(`git describe --tags`), falling back to the Cargo version without a repository,
and a hover card with the bundled third-party software. The curated inventory
lives in `THIRD-PARTY.md`.

One command releases:

```bash
cargo run -p xtask -- release patch    # or minor, major
cargo run -p xtask -- release --version 0.1.0   # first tag on an existing commit
cargo run -p xtask -- release minor --dry-run   # print the plan, write nothing
```

It refuses a dirty tree, a branch other than `main`, a HEAD that is already
tagged, or a remote with commits you do not have. Then it syncs `Cargo.toml`,
`src-tauri/Cargo.toml` and `tauri.conf.json`, refreshes `Cargo.lock`, commits
`chore(release): vX.Y.Z`, tags and pushes with the tag.

The release workflow builds every platform, runs the tests with epubcheck, and
publishes the GitHub release with a body generated from the conventional commits
since the previous tag (`scripts/release-notes.sh`; run it without arguments to
preview the next release). A matrix job that fails on a code or test issue is
repaired in place: fix it on `main`, move the same tag to the fix, push branch
and tag, and re-run the workflow on the tag (`gh workflow run release.yml --ref
vX`). The release is rebuilt and updated, and a build that never shipped does
not get a junk patch version.

Enable the guard once per clone:

```bash
git config core.hooksPath scripts/githooks
```

From then on a push to `main` must carry the tag for the version in
`Cargo.toml` in the same push. Bypass it deliberately with
`S2E_SKIP_VERSION=1 git push`; `git push --no-verify` also skips it.

</details>

## License

AGPL-3.0-only. The project links MuPDF, so published binaries and source share
the same licence; GitHub releases are compatible. A non-AGPL or App Store build
would need `pdf.rs` ported to pdfium.

Released builds also bundle Tesseract 5.5.3 and `spa.traineddata` from
`tessdata_fast` 4.1.0, both Apache-2.0. Their licences ship inside the release
(`tesseract/LICENSES/`, `tesseract/THIRD-PARTY.md`); Tesseract itself is not part
of this repository.
