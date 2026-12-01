# Real corpus (not in the repository)

The acceptance tests in `crates/core/tests/corpus.rs` run only when
`SCORE2EBOOK_CORPUS` points at a **born-digital** music-theory PDF:

```bash
SCORE2EBOOK_CORPUS=/path/to/your/book.pdf cargo test -p score2ebook-core --test corpus
```

Any book works as long as its notation is vector text/drawings rather than a
scanned image. Phase 2 will add the scanned branch.

Book files are never copied into this repository, and no test quotes their text.
