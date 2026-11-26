# ADR 0004: Replaceable full-text search

Status: accepted; not implemented yet — suggestions currently use a LIKE query in `storage`, FTS5 remains the planned first backend.

## Context

Search covers URLs, titles, history, bookmarks and saved page text, and must work for mixed Chinese, Japanese and English content. SQLite FTS5 is the simplest first backend, but its tokenization or ranking may not meet the quality or latency budget. Committing to it in application code would make a later switch expensive.

## Decision

Define a `SearchBackend` interface so the application does not depend directly on FTS5 or Tantivy.

- Begin with FTS5 (`SqliteFtsBackend`) when browser data features are implemented.
- Tantivy remains a future replaceable backend, not a second mandatory index.
- Tokenization is abstracted (English words, Chinese segmentation, Japanese segmentation, URLs/domains) and index rebuild is designed in from the first version, so a tokenizer or engine change can regenerate the index.

## Consequences

- UI and search services see only `SearchBackend`; FTS5 or Tantivy details stay behind it.
- Tantivy is evaluated only against real multilingual data and agreed latency/quality budgets, not theoretical performance.
- Tantivy is a library, not a server: adopting it means owning index directories, commits, merges, deletion sync and crash recovery.

Details: `TECHNICAL_DESIGN.md` §7.
