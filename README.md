# Min-Next

<img src="assets/icons/min-next-256.png" width="112" align="right" alt="Min-Next icon">

Rust + GPUI Kit + CEF desktop browser, rebuilding the interaction model and visual language of [Min Browser](https://minbrowser.org) on a native macOS shell.

> Status: **M0 + first integration step**. The GPUI shell now has Min-style chrome (tab band + centered address/search field), a platform-neutral `BrowserEngine` contract, and a macOS CEF backend behind an optional feature. First-responder handoff between the chrome and the page is wired and verified through debug logs; typing/IME inside the page, resize and DPI are not validated yet.

## Current decision

- UI: [GPUI Kit](https://github.com/longbridge/gpui-kit) (`gpui-kit`) — desktop application layer on top of GPUI, bundling GPUI, GPUI Base, GPUI Component and default assets behind one dependency. Pinned at `gpui-kit 0.11.0` in `Cargo.lock`.
- Front end: replicate Min Browser's layout, styling and behaviour; prefer `gpui_kit::component` widgets and native macOS affordances over custom re-implementations (see `docs/TECHNICAL_DESIGN.md` §4.6).
- Web engine: CEF / Chromium behind `browser-engine`, enabled with `--features cef` (macOS only for now).
- Data: SQLite later; not part of M0.
- Search: FTS5 first, Tantivy behind a replaceable interface if needed.

## Repository layout

```text
Cargo.toml                    Cargo workspace (edition 2024, version 0.1.0, MIT)
rust-toolchain.toml           stable channel + rustfmt + clippy
crates/app/                   package `min-next-app`: GPUI shell, Min-style chrome
  src/main.rs                 entry, actions, engine pump
  src/types.rs                constants, Command, TabInfo/Task state
  src/platform.rs             window/engine setup and view placement
  src/icon.rs                 macOS dock icon for unbundled runs (light/dark)
  src/shell.rs                Shell construction, accessors, persistence
  src/editor.rs               address/search Enter, bangs, navigation commits
  src/tabs.rs / tasks.rs      tab lifecycle and task groups
  src/chrome.rs / render.rs   title bar and root layout
  src/search_panel.rs         suggestions, bang autocomplete, places views
  src/task_sheet.rs           full-window task sheet
  src/find.rs / palette.rs    find bar and command palette
  src/view_runtime.rs        per-tab CEF view lifetime (lazy create, hide/show)
  src/settings.rs / menu.rs   settings sheet, menus and focus mode
  src/instant.rs / remote.rs  DuckDuckGo instant answers and completions
  src/reader.rs               in-place reader view extraction
  src/bookmarks.rs            bookmark tag filters and the inline editor
  src/password.rs             login capture/autofill (Keychain) and the viewer
  src/downloads.rs            download tracking and downloads panel
  src/appkit.rs               macOS: makes GPUI's NSApplication class CEF-compatible
  src/suggestions/            plugin pipeline (mod/plugins/bangs/calculator/places/tests)
crates/browser-engine/        package `browser-engine`
  src/lib.rs                  BrowserEngine contract, types, mock backend
  src/cef_backend/            CEF backend (feature `cef`, macOS)
    mod.rs                    engine, client, lifecycle
    handlers.rs               find/request/download/load/display handlers
    platform_view.rs          NSView hide/show/frame helpers
crates/storage/               package `storage`: history + FTS5 + tasks + bookmarks/tags + saved logins (schema v9)
  src/lib.rs                  Storage API
  src/schema.rs               schema versions, migrations, helpers
assets/icons/                 app icon: light/dark SVG masters, PNG sizes, .icns, AppAssets.xcassets
scripts/verify-m0.sh          size guard + cargo fmt --check + cargo check + cargo test
scripts/generate-icons.sh     rebuilds PNG/.icns and the asset catalog from the SVG masters
scripts/bundle-macos-app.py   assembles the macOS .app bundle with CEF helpers
docs/                         guides, technical design, M0 checklist, ADRs
```

Every Rust source file stays at or below 750 lines; `scripts/verify-m0.sh` fails when one grows past that limit.

## Quick start (mock engine)

```sh
cargo run -p min-next-app
```

You get a 1120×760 window (minimum 560×360) with Min-style chrome in a single 36 px title bar (Min's macOS navbar height):

- Tab mode: traffic lights inset on macOS, a back chevron, flat tabs that share the bar evenly (active tab white, inactive light gray, close button on the active tab), and "+" / "≡" on the right.
- Search mode (Cmd+L, "≡", or a new tab): the address/search field replaces the tabs and a suggestion panel drops below it, listing session URLs, a search row and a preview card.
- Enter navigates; text with a scheme is used as-is, text containing a dot and no spaces becomes `https://…`, anything else becomes a DuckDuckGo search.
- Tasks, tab order and the selected task/tab are saved to the same database and restored on launch, and finished page loads are written to a SQLite history (schema v9: `history` with unique `url` + `visit_count`, plus an FTS5 index kept in sync by triggers). The suggestion panel runs plugins in order — calculator → history (FTS5 prefix, bm25 rank) → bookmarks → open tabs → bangs → search — and shows a preview card for the first page hit.
- Shortcuts mirror Min's key map (`js/util/keyMap.js`): Cmd+T/W, Shift+Cmd+T restore, Cmd+L or Cmd+K location (selects all), Cmd+1–8, Cmd+9 last tab, Shift+Cmd+9 first tab, Ctrl+Tab / Ctrl+Shift+Tab, Option+Cmd+←/→, Cmd+←/→ back/forward, Cmd+R or F5, Cmd+F find in page, Cmd+= / Cmd+- / Cmd+0 zoom (in/out/actual size), Esc close-overlay/editor-or-stop, Cmd+N new task, Shift+Cmd+E task sheet, Cmd+[/] previous/next task, Shift+Cmd+B bookmarks view, Shift+Cmd+H history view, Shift+Cmd+R reader view, Shift+Cmd+J downloads, Shift+Cmd+F focus mode and Ctrl+Cmd+F full screen. The native menu bar and the command palette dispatch the same actions.
- Find in page: Cmd+F (or Edit → Find) opens a bar over the page with "Search in Page", an "n of m matches" counter, ↑/↓ and close; Enter/Shift+Enter step through matches. Esc, tab/task switches and navigation close it.
- Suggestions: the panel runs plugins in order — calculator ("2+2" → 4, click to copy) → history (FTS5) → bookmarks (★) → open tabs → !bangs (e.g. `!gh rust`, `!w niagara`) → custom bangs → web search; DuckDuckGo completions fill the remaining space (up to three) when the other plugins produced at most three rows.
- Instant answers: typing four or more characters of a non-URL (and not starting with `!`) debounces 180 ms, then asks DuckDuckGo's instant-answer API; the first abstract, `Answer` or related topic renders as a card above the suggestions with a "Results from DuckDuckGo" attribution. Private tabs and URL input never send a request, and stale responses are dropped when the text changes.
- Bangs: typing `!` or a partial phrase like `!g` lists search bangs, built-in command bangs (settings, back, forward, new task, add bookmark, clear history, history, bookmarks, switch/move/close/name task) and your own custom bangs, most-used first. Clicking or pressing Enter runs a command bang, fills a search/custom bang with a trailing space, or opens the bang's URL once an argument is typed (Enter on `!gh rust` goes straight to GitHub). Settings (`Cmd+,`) adds and removes custom bangs as `!phrase` + a URL containing `%s`; usage counts and custom bangs are stored in the database.
- Passwords: pages get a capture/autofill script; submitting a login shows an in-page "Save password for host?" bar, saved logins are stored in the macOS Keychain (SQLite keeps origin/username), and the next visit fills the form automatically. Settings → Saved Passwords (or the palette) lists and deletes them. The page↔host channel is a cancelled `https://minnextpass.invalid/q/…` navigation; the browser takes the origin from the frame's own URL.
- Reader view: Shift+Cmd+R (or View → Reader View / the palette) extracts the current article in place — site chrome and styles are dropped, the densest paragraph container becomes a 700 px serif column, and a second press or Cmd+R reloads the original page. Pages under ~400 characters of article text are left untouched.
- Downloads: the CEF download handler saves to `~/Downloads` (renaming on collisions) and the title bar shows a "⤓ n" indicator while downloads exist; Shift+Cmd+J, File → Downloads or the indicator toggle a panel with progress, click-to-open, reveal-in-Finder and clear.
- Task bangs: `!task <name|number>` switches tasks (empty opens the task sheet), `!movetotask <name>` moves the active tab to a task and creates one when nothing matches, `!closetask [name|number]` closes a task (the current one by default) and `!nametask <name>` renames it. `!task` / `!movetotask` autocomplete fills the phrase and lists the other tasks, plus a "New task" row for an unmatched name.
- History and bookmark views: type `!history` in the address field to list recent pages and `!bookmarks` for the bookmark list — newest first under relative-date headings ("Just now" … "Today" … "Month YYYY"), title + URL rows, ★ on bookmarked history rows, a hover "×" that deletes that entry, and Enter opens the first match once a filter is typed. Shift+Cmd+H / Shift+Cmd+B (or the File menu) open the same views with the phrase pre-filled.
- Private tabs: Shift+Cmd+P (or the menu) opens a tab marked "⊘" that never enters history or suggestions; per-task closed-tab history is restored with Shift+Cmd+T, and tab rows in the task sheet can be dragged onto another task (drop on a row to insert there, on the background to append); closed-tab stacks are saved per task.
- Bookmarks: Cmd+D (or the menu's Bookmark This Page / Remove Bookmark) toggles a bookmark for the active page; bookmarked pages get a ★ in the tab title and appear in the suggestion panel between history and open tabs. Bookmarks carry tags: `!addbookmark reading #later` adds/merges them, `!bookmarks #read` filters by tag prefix (several tags must all match), the view shows clickable tag chips (selected and suggested), and each row's ✎ opens an inline editor for tags with Save/Delete. Esc closes the editor first.
- Native menu bar: Min Next (Settings…, Quit), File (tabs/tasks/bookmark, Bookmarks, History, reload/close, palette, settings), Edit (Find) and View (task sheet, Zoom In/Out/Actual Size, Focus Mode with a live checkmark, Toggle Full Screen).
- Settings: Cmd+, opens a small sheet with a "Record browsing history" switch (stored in the database), a history count with Clear History, and a custom-bang editor (add/remove `!phrase` → URL, `%s` required).
- Command palette: Cmd+E (or the menu) opens a centered palette that filters commands as you type; ↑/↓ move the highlighted row (wrapping), Enter runs it, rows also run on click and show their shortcuts.
- Menu: the "⋯" button (always visible) opens New Tab, New Task, Reload, Bookmark This Page, Focus Mode and Quit; Focus Mode hides the back/forward, "+" and task buttons, keeps tabs, explains Min's rules when it turns on, and shows the same notice when you try to open tabs, tasks or switch tasks while it is on.
- Tasks: Shift+Cmd+E (or "≡") opens the full-window task sheet with a centered search field, per-task collapse, inline rename (Enter commits, Esc cancels), creation date, trash button and a New Task bar; tab rows show title left and URL right. Cmd+N creates a task and enters edit mode, Cmd+] / Cmd+[ switch tasks, and clicking a row jumps to that task and tab.
- Min tab semantics: clicking the active tab opens the editor, middle-click or a downward wheel swipe closes a tab, the close button appears on hover, and tabs can be dragged to reorder (Option+Shift+Cmd+←/→ also moves the active tab). Clicking the page area dismisses the editor.
- Tabs keep their browser alive: switching just hides one CEF view and shows the other, so page state, scroll position and back/forward history survive; task switches behave the same.
- The page sits beneath the GPUI layer: overlays (palette, settings, find bar, downloads) draw over it, and clicks in the page area reach the web view unless an overlay or the address editor is open.
- The chrome, panels, new-tab page and gpui-component inputs follow the macOS light/dark appearance and switch live; CEF pages receive the system `prefers-color-scheme`. There is no per-app theme setting yet.
- Site icons: CEF reports the page's favicon URL, the app downloads it on the background executor, and tabs plus new-tab tiles show it (letter avatar until it loads). Icons are cached per origin in memory for the session; private tabs never fetch one.
- Blank tabs start in the address editor and show a new-tab page behind it: the task name and up to eight most-visited sites (letter avatar, title and host). Clicking a tile opens it; Enter in the editor still navigates, Esc returns to the page.
- The mock engine answers immediately, so tab titles update without any web content.

Logging goes to stdout at `info` level; `RUST_LOG=debug` also logs browser events.

## CEF backend (optional, macOS)

```sh
export CEF_PATH="$HOME/.local/share/cef"    # one-time, see docs/DEVELOPMENT.md
./scripts/build-macos-app.sh --cef --run    # build + bundle + open
```

`scripts/build-macos-app.sh` builds the mock binary by default (`--release` for release, `--run` to launch); with `--cef` it builds the CEF feature and assembles `target/bundle/Min Next.app`.

To distribute, package the release bundle as a DMG (unsigned, not notarized):

```sh
./scripts/build-macos-app.sh --cef --release
./scripts/package-dmg.sh   # target/dmg/Min-Next-<version>-macos-<arch>.dmg
```

The bundled app renders real pages in the area below the chrome (verified: `https://example.com/` loads with title "Example Domain"). macOS requires this bundle layout; running the bare binary fails because CEF cannot find `icudtl.dat`. The bundle copies the CEF framework and creates one Helper app per child-process type (~434 MB).

Limitations today: every tab keeps its CEF view alive once opened (switching hides one NSView and shows another, preserving page state and history), but hidden live views are not throttled by CEF and memory grows with the number of tabs kept live (once 10 views are open, the least-recently-used inactive view is closed and reloads its URL when selected again); CEF is composited as a sibling view **below** GPUI's view, so the command palette, settings, task sheet, find bar and downloads paint above the page and page clicks pass through when no overlay is open (AppKit routing log-verified; pixels not verified visually); suggestions cover calculator, history (FTS5), bookmarks, open tabs, built-in and custom bangs, a DuckDuckGo instant-answer card and up to three DuckDuckGo completions, but not grouped results; the instant-answer card has no image, no colour/currency formats and shows only the first related topic (layout itself unverified); remote completions appear only when the local plugins produced at most three rows and do not mark site-versus-search rows; the `!history` / `!bookmarks` views cap at the 10 newest entries (no scrolling, no bookmark import, no Clear History button) and group by UTC day boundaries; bookmark tags filter by prefix with no tag rename/delete-all menu, and the inline editor changes tags only (titles stay as saved) with its layout unverified; bangs autocomplete at most 8 rows, custom bangs need `%s` and use the phrase as their snippet, task lists show names only (no last-activity dates or the brief task-sheet flash), and Min's screenshot/import/export/content-blocking bangs are not ported; find in page lacks Cmd+Enter follow-link and the PDF path, and its bar is a GPUI overlay whose look is unverified; reader view is a heuristic in-place extraction (no automatic entry rules, byline, print or font controls) whose look is unverified; passwords cover main-frame logins only (no subframe forms, HTTP basic-auth dialog, per-site "never save" or external managers like Bitwarden/1Password), prompts depend on the Keychain via the `security` CLI (a locked keychain can prompt), and the viewer/save bar looks are unverified; downloads always target ~/Downloads with no cancel/pause/resume, save dialog, drag-out or auto-hide, and the panel's look is unverified; zoom is per tab (0.5–3.0 in 0.2 steps) but is not persisted across launches and has no Cmd+scroll gesture or zoom indicator; tasks persist (including collapse, creation date, the private flag and the closed-tab stack); private tabs run in an isolated in-memory CEF request context (shared within one run, dropped on exit); focus mode covers the core rules (entering shows Min's explanation dialog; privacy settings are not ported) and now includes full screen (Ctrl+Cmd+F); the command palette has no grouping and no scroll-follow when the highlighted row moves below the panel; the new-tab page ranks history visits only (no background image, pinning or reordering); favicons are fetched with `ureq` (no cookies or system proxy), held in memory only, and fall back to a letter avatar; the theme follows the system with no in-app light/dark/auto setting; input/focus/IME/resize/DPI inside the web view are unverified, except that editors and the page swap AppKit first responder correctly (`focus_host_view` / `CefBrowserHost::SetFocus`) and window resizes now reach the NSView (polled placement plus an autoresizing mask) — both verified through debug logs, not visually. While the page owns first responder, CEF's `KeyboardHandler` consumes a whitelist of Cmd/Ctrl combinations and forwards them to GPUI as `HostShortcut` events (`cmd-t`, `ctrl-tab`, …); every other key, including clipboard/undo and Esc, stays with the page. The whitelist and its GPUI tokens are unit-tested, but native-key delivery itself could not be exercised here because synthetic keystrokes are blocked. `docs/MIN-INTERACTION.md` tracks each behaviour against Min's source.

## Dependencies

Direct dependencies are versioned in `[workspace.dependencies]` (`Cargo.toml`) and inherited with `.workspace = true`; `gpui-kit` is declared in `crates/app/Cargo.toml`, `cef` is an optional dependency of `browser-engine`, `objc2` is a macOS-only dependency of `app` (dock icon and the CEF NSApp patch), `ureq` (rustls + gzip, no cookies) fetches DuckDuckGo instant answers, `url`/`base64` parse the password channel, and `app` uses `serde`/`serde_json` for settings JSON. Refresh everything the requirements allow with `cargo update`, then re-run `./scripts/verify-m0.sh`. Last refreshed 2026-11-26 (`gpui-kit` 0.11.0, `cef` 156.7.0 / CEF 156.0.31, `ureq` 3.5.2).

## Verification

```sh
./scripts/verify-m0.sh
```

Runs formatting, workspace checks and tests. Results and open items are in `docs/M0-CHECKLIST.md`. There is no CI workflow and no git remote yet; every result is a local macOS (arm64) run.

## Documentation

| Document                                                          | Purpose                                                                     |
| ----------------------------------------------------------------- | --------------------------------------------------------------------------- |
| [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)                        | Toolchain, build commands, CEF setup and bundle, integration constraints    |
| [docs/TECHNICAL_DESIGN.md](docs/TECHNICAL_DESIGN.md)              | Architecture, module boundaries, UI spec, data and search design (中文)      |
| [docs/MIN-INTERACTION.md](docs/MIN-INTERACTION.md)                | Min Browser interaction analysis with source references and coverage       |
| [docs/M0-CHECKLIST.md](docs/M0-CHECKLIST.md)                      | M0 acceptance checklist, verification log, known gaps                       |
| [docs/ADR/0001-gpui.md](docs/ADR/0001-gpui.md)                    | ADR 0001: GPUI Kit as the native UI layer                                   |
| [docs/ADR/0002-cef.md](docs/ADR/0002-cef.md)                      | ADR 0002: CEF as the browser engine                                         |
| [docs/ADR/0003-sqlite.md](docs/ADR/0003-sqlite.md)                | ADR 0003: SQLite as the primary store                                       |
| [docs/ADR/0004-search-backend.md](docs/ADR/0004-search-backend.md) | ADR 0004: Replaceable full-text search backend                             |

## M0 completion status

- [x] Cargo workspace and module boundaries created
- [x] GPUI Kit shell prototype source added
- [x] Browser engine interface and mock implementation added
- [x] `cargo fmt`, `cargo check`, `cargo test` pass; app launches on macOS (arm64)
- [x] CEF runtime launches on macOS (upstream `cefsimple`, CEF 156.0.31, 2026-11-26)
- [x] CEF renders inside a GPUI window on macOS (CEF backend behind `--features cef`, page load verified)
- [x] Min-style chrome: single title bar, flat tabs, on-demand address/search field with suggestions (active tab only)
- [x] Keyboard shortcuts: Cmd+T / Cmd+W / Cmd+L / Cmd+R / Cmd+[ / Esc
- [x] Focus handoff: the chrome and the page swap AppKit first responder; ⌘ shortcuts dispatch while the page is focused (macOS; debug logs)
- [ ] Validate typing, IME, resize and DPI for the embedded view
- [x] Keep one persistent CEF view per tab instead of reloading on switch
- [ ] CI workflow (none exists)
- [ ] CEF runtime launches on Windows / Linux
- [ ] Confirm graceful shutdown and helper-process lifecycle (only forced termination tested)

**Do not call M0 complete until the unchecked platform integration items pass.**