# Quality-review tracking files

The orchestrator maintains two files in the chosen tracking directory.

## `quality-review.json`

The JSON file is the machine-readable source of truth. It follows
`../assets/quality-review.schema.json`.

Top-level fields:

- `version`: currently `1`.
- `source`: source PDF or `.S2E` path.
- `output`: exported EPUB path.
- `page_range`: inclusive zero-based `[first, last]` page range.
- `status`: `planned`, `running`, `blocked`, or `complete`.
- `batches`: ordered batch plan and progress.
- `findings`: all text, visual, and cross-page findings.
- `decisions`: questions waiting for or recording user input.
- `summary`: counts by severity and review state.

### Batch

```json
{
  "id": "batch-001",
  "pages": [0, 1, 2, 3, 4],
  "status": "complete",
  "text": "complete",
  "visual": "complete"
}
```

Batch status is `pending`, `running`, `blocked`, or `complete`. The `text` and
`visual` fields use the same states.

### Finding

```json
{
  "id": "finding-0001",
  "page": 3,
  "kind": "text",
  "severity": "major",
  "summary": "Paragraph is split into isolated fragments.",
  "evidence": {
    "source": "Page text block 7 ends with 'the'.",
    "output": "EPUB page 3 contains a one-word paragraph 'the'."
  },
  "proposed_action": "Merge the fragment with the following paragraph.",
  "status": "open"
}
```

`page` may be `null` for a cross-page issue. `kind` is one of `text`, `figure`,
`crop`, `rotation`, `order`, `notation`, or `other`. `status` is `open`,
`resolved`, or `accepted`.

Evidence must be specific enough to reproduce: page and block IDs, paragraph
text, image paths, rectangle coordinates, or route responses. Do not copy long
passages from the user's book into the tracking file; quote only the minimum
needed to identify the defect.

### Decision

```json
{
  "id": "decision-0001",
  "page": 8,
  "question": "Should this diagram remain an image or be reconstructed as text?",
  "options": ["Keep as image", "Convert labels to text"],
  "recommendation": "Keep as image",
  "user_decision": null,
  "status": "pending"
}
```

Decision status is `pending`, `answered`, or `cancelled`.

### Summary

```json
{
  "pages_reviewed": 12,
  "pages_total": 20,
  "findings": { "blocker": 1, "major": 2, "minor": 3, "note": 1 },
  "open_blockers": 1,
  "open_majors": 2,
  "decisions_pending": 1
}
```

Update the summary after every batch and decision. The Markdown file must show
the same counts.

## `quality-review.md`

The Markdown file is the human-facing progress report. Keep it concise:

- source, output, page range, and status;
- batch progress table;
- findings table sorted by severity and page;
- decisions needed;
- approved remediation and verification;
- final summary and remaining limitations.

Do not use the Markdown file as a scratchpad. Durable findings and decisions
belong in the JSON; the Markdown file summarizes them.
