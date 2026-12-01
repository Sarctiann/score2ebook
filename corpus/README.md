# Real corpus (not in the repository)

The acceptance test in `crates/core/tests/corpus.rs` runs only when the
`SCORE2EBOOK_CORPUS` environment variable points at a directory containing:

- `born-digital.pdf` — born-digital, two-column, notation in the Petrucci
  font. Phase 1 target.
- `scanned.pdf` — scanned, bilevel, bad OCR layer.
  Phase 2 target.

Neither file is copied into this repository, and no test quotes their text.

```bash
SCORE2EBOOK_CORPUS=~/music-library cargo test -p score2ebook-core --test corpus
```
