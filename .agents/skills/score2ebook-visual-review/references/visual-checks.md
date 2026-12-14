# Visual-review checks and proposed edits

## Severity guide

| Severity | Use when |
| --- | --- |
| `blocker` | A required score or figure is missing, unreadable, or materially cropped. |
| `major` | A crop is tilted, cuts notation, includes unrelated content, or breaks teaching order. |
| `minor` | A small margin or association issue does not hide content. |
| `note` | The intended figure/text treatment or order needs a user decision. |

## Proposed-edit examples

### Turn a region into a figure

```json
{"op":"region","id":12,"kind":"figure"}
```

### Turn a figure back into text

```json
{"op":"region","id":12,"kind":null}
```

### Update geometry or manual rotation

Read the current page, modify the full `regions` array, then send it to
`PUT /api/page/{index}/regions`. Preserve every region ID and all unrelated
fields.

### Reorder the page

Read the current `flow`, reorder the references, then send the full array to
`PUT /api/page/{index}/flow`.

```json
{"flow":[{"kind":"text","block":1},{"kind":"region","region":2},{"kind":"text","block":3}]}
```

## Evidence checklist

- source page index;
- region ID and current rectangle;
- source image path or crop path;
- exported image path;
- what is missing, tilted, clipped, or out of order;
- why the proposed change preserves the teaching intent;
- verification step after re-export.

## Common false positives

- A caption outside the crop but correctly placed in the flow.
- A region that looks tight but includes every meaningful mark.
- A local deskew that differs from the page skew.
- A figure that should remain an image even when its labels are readable text.
- A shaded advice panel or practice list mistaken for a figure.
- A text-only page reported as missing a figure merely because it has no score
  regions.

## Common missed defects

- A small chord symbol or lyric outside the crop boundary.
- A figure captured at a slight angle.
- A diagram converted to fragmented text.
- A score emitted after the notes that explain it.
- An editor note moved away from the passage it annotates.
