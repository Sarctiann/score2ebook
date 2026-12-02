# Real corpus (not in the repository)

The acceptance tests in `crates/core/tests/corpus.rs` run only when
`SCORE2EBOOK_CORPUS` points at a **born-digital** music-theory PDF:

```bash
SCORE2EBOOK_CORPUS=/path/to/your/book.pdf cargo test -p score2ebook-core --test corpus
```

The scanned acceptance runs when `SCORE2EBOOK_SCAN_CORPUS` points at a scanned
music-theory PDF:

```bash
SCORE2EBOOK_SCAN_CORPUS=/path/to/a/scanned-book.pdf \
  cargo test -p score2ebook-core --test corpus_scan
```

Any book works as long as its notation is vector text/drawings (first variable)
or a page image with readable text (second). Book files are never copied into
this repository, and no test quotes their text.
