# ADR 0003: SQLite as the primary store

Status: accepted; schema v7 implemented on 2026-11-26 (history + FTS5 + task workspace + bookmarks + private tabs + closed-tab stacks); driver `rusqlite` (bundled).

## Context

Bookmarks, history, sessions, settings and download metadata need a local, transactional store that works identically on macOS, Windows and Linux. The full-text index (ADR 0004) must stay consistent with that data.

## Decision

SQLite is the authoritative store for bookmarks, history, sessions, settings and download metadata.

- Access goes through the `storage` crate; UI code never writes SQL. Versioned migrations (`PRAGMA user_version`) live in `crates/storage/src/lib.rs`: v1 history, v2 FTS5, v3 task/tab workspace, v4 task collapse/created-at, v5 bookmarks, v6 tabs.private, v7 closed_tabs. Settings reuse the `meta` table added in v3.
- Driver: `rusqlite` with the bundled SQLite build — no system dependency, synchronous API fits the current single-connection, main-thread workload.
- Schema changes are versioned migrations, and the schema version is checked at startup.
- The connection strategy (single connection, pool or dedicated thread) is decided in a concurrency prototype; no long transactions on the UI event thread.

## Consequences

- FTS5 is the initial full-text backend because it lives in the same database and file, which keeps indexing transactional with the data it indexes. Until it lands, suggestions use a LIKE-based prefix/contains query (see ADR 0004).
- The single connection is owned by the app (main thread). Move queries to a dedicated thread or pool when they grow beyond simple lookups.
- History deletion must also update the search index, and the index must be rebuildable from SQLite.
- Private-window data never enters the regular history or index.

Details: `TECHNICAL_DESIGN.md` §6.
