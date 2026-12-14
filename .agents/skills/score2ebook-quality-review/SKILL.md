---
name: score2ebook-quality-review
description: Use when auditing a score2ebook conversion for text, figures, crops, rotation, reading order, and overall quality, especially when the work must be batched across pages and tracked for user decisions
---

# Score2ebook Quality Review

Orchestrate a read-only audit of a score2ebook conversion. Inspect the source and
output, batch the work, delegate to the text and visual review skills, record
evidence, and ask the user to decide ambiguous cases. Do not mutate the project
until the user approves a remediation plan.

## Inputs

Confirm these before reviewing:

- source PDF or `.S2E` bundle;
- exported EPUB;
- optional detection report;
- page range;
- tracking directory, defaulting to `docs/s2e-review/`;
- whether subagents are permitted for each batch.

Work on a copy of the source bundle. Never overwrite the only copy of a book.

## Workflow

1. **Load the core skill.** Load `score2ebook` and use its CLI/API contract.
2. **Inspect metadata.** Read `GET /api/meta` and `GET /api/review`; record page
   count, unresolved findings, settings, source, project, and output paths.
3. **Extract output pages.** Use the script in the `score2ebook-text-review`
   skill to produce page-ordered EPUB text and image metadata.
4. **Create the plan.** Divide the selected pages into batches. Start with five
   pages per batch, then adjust to the available context and image budget.
5. **Ask before dispatch.** Ask the user before every subagent batch. A previous
   approval covers only that dispatch. If permission is declined, run the batch
   inline.
6. **Review each batch.** Load `score2ebook-text-review` and
   `score2ebook-visual-review`. For every page, compare source and output and
   record evidence, severity, and proposed action.
7. **Update tracking.** Write `quality-review.json` after every batch and refresh
   `quality-review.md` after every batch and decision.
8. **Aggregate.** Look for missing sections, duplicated content, broken continuity,
   repeated crop defects, and reading-order problems across pages.
9. **Ask about decisions.** Present blockers and ambiguous choices with options
   and a recommendation. Record the user's answer in both tracking files.
10. **Remediate only after approval.** Use `score2ebook` to apply approved edits,
   save the bundle, re-export, and re-run the affected checks.

## Tracking contract

Use the templates and schema in `assets/`. Read `references/tracking.md` before
editing the JSON.

Required behavior:

- one finding per distinct issue;
- zero-based source page indices;
- evidence that another agent can reproduce;
- separate confirmed defects from proposed changes;
- no page is clean while it has an open blocker;
- a batch is complete only when every page has text and visual results;
- user decisions remain pending until an answer is recorded.

## Severity

| Severity | Meaning |
| --- | --- |
| `blocker` | Missing, corrupted, unreadable, or materially misleading content. |
| `major` | Substantially wrong or hard to read; needs a fix or explicit acceptance. |
| `minor` | Localized issue with limited impact. |
| `note` | Observation or user decision. |

## Completion criteria

The review is complete when:

- every selected page has text and visual results;
- every blocker is fixed and verified, or explicitly accepted by the user;
- every major is fixed, verified, or explicitly accepted;
- the JSON and Markdown summaries agree;
- the final EPUB exists and was re-checked after the last approved change;
- remaining notes are listed for the user.

## Guardrails

- Review is read-only by default.
- Do not invent page text, IDs, rectangles, or figure intent.
- Do not treat unresolved detection findings as proof of a defect; inspect them.
- Do not report a batch clean because a script succeeded; read the evidence.
- Do not dispatch subagents without permission.
- Do not apply broad fixes when the evidence covers only a few pages.
