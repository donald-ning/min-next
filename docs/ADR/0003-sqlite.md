# ADR 0003: SQLite as the primary store

Status: accepted; not implemented in M0; database driver (`rusqlite` or `sqlx`) undecided.

## Context

Bookmarks, history, sessions, settings and download metadata need a local, transactional store that works identically on macOS, Windows and Linux. The full-text index (ADR 0004) must stay consistent with that data.

## Decision

SQLite is the authoritative store for bookmarks, history, sessions, settings and download metadata.

- Access goes through a `storage` layer with repository interfaces (`history/`, `bookmarks/`, `sessions/`, `settings/`); UI and services do not write SQL.
- Schema changes are versioned migrations, and the schema version is checked at startup.
- The connection strategy (single connection, pool or dedicated thread) is decided in a concurrency prototype; no long transactions on the UI event thread.

## Consequences

- FTS5 is the initial full-text backend because it lives in the same database and file, which keeps indexing transactional with the data it indexes.
- History deletion must also update the search index, and the index must be rebuildable from SQLite.
- Private-window data never enters the regular history or index.

Details: `TECHNICAL_DESIGN.md` §6.
