# M0 checklist and results

This file is the single source of truth for M0 status. `README.md` and §12 of `TECHNICAL_DESIGN.md` summarize it and must not claim more than what is recorded here.

## Verification log

Newest entry first. Every entry is a local run; the repository has no CI workflow.

### 2026-11-26 — macOS (arm64), Rust 1.100.0 (`stable`), `gpui-kit` 0.11.0

Sequence of this session, so the numbers below are read against the right version:

1. Re-verified the existing state on `gpui-kit` 0.8.1: all checks passed.
2. Raised the requirement in `crates/app/Cargo.toml` to `gpui-kit = "0.11"`.
3. Ran `cargo update`, which moved every locked dependency to the latest compatible version (821 packages in `Cargo.lock`).

Results for step 3, the current state:

- `./scripts/verify-m0.sh` — pass:
  - `cargo fmt --all -- --check` — pass
  - `cargo check --workspace` — pass
  - `cargo test --workspace` — pass (2 tests in `browser-engine`, 0 in `app`)
- `cargo run -p min-next-app` — process starts and keeps running (15 s observed). The window content was not visually inspected in this run; the rendering claim comes from the 2026-10-27 entry, which was made on `gpui-kit` 0.8.1.

Locked versions of the direct dependencies: `gpui-kit` / `gpui-base` / `gpui-component` 0.11.0, `anyhow` 1.0.105, `thiserror` 2.0.21, `tracing` 0.1.44, `tracing-subscriber` 0.3.23, `serde` 1.0.229, `serde_json` 1.0.154. Two transitive packages stay behind the latest release because another crate's requirement pins them: `generic-array` 0.14.7 (0.14.9 available) and `wgpu` 30.0.1 (30.0.2 available).

Warnings reported by Cargo during the run (none blocking):

- `browser-engine`: unused dependency `anyhow` (the crate only uses `thiserror`).
- Workspace: unused workspace dependencies `serde` and `serde_json` (no crate inherits them yet).
- Workspace: `workspace.package.repository` is declared but not inherited by any member.

#### CEF `cefsimple` smoke test (same machine)

Run from an upstream `cef-rs` checkout in `/tmp/cef-rs-smoke` (`dev`, revision `7b6bf84`), not from this workspace. Steps and commands are in `DEVELOPMENT.md`, "CEF validation".

- CEF 156.0.31 / Chromium 156.0.8078.100, macOS arm64 minimal archive, 353 MB extracted to `~/.local/share/cef`; `cefsimple.app` bundle 332 MB.
- Browser process stays up and spawns six helpers: GPU, network service, storage service, three renderers.
- `SIGTERM` to the browser process: all seven processes exit within one second, no leftovers.
- Not verified: the page content (no visual inspection; the default URL is `https://www.google.com/`), and graceful shutdown via CEF's message loop or Cmd+Q.
- CEF warns that `CefSettings.root_cache_path` is unset and writes to `~/Library/Application Support/CEF`; the adapter must override this.
- Windows and Linux are untested.

#### GPUI + CEF same-window spike (same machine)

Throwaway crate in `/tmp/gpui-cef-spike` (not part of this workspace), against the same CEF 156.0.31 and `gpui-kit` 0.11.0. A 1000×700 GPUI window with a 40 px toolbar hosts a CEF child view (`WindowInfo::set_as_child`) covering the remaining 1000×660.

What worked:

- CEF initialized with `external_message_pump`, pumped by `do_message_loop_work()` from a GPUI foreground task every 8 ms on the main thread. No separate CEF message loop; GPUI keeps owning NSApplication.
- Browser created as an NSView subview of GPUI's window view, addressing the view through `raw_window_handle` (`AppKitWindowHandle::ns_view`). GPUI's view is not flipped, so bounds use a bottom-left origin.
- `https://example.com/` loaded end-to-end inside the window: `on_load_end` with HTTP 200, three renderers plus GPU/network/storage helpers, main process stable for 25 s.
- `SIGTERM` to the browser process: all six processes exit within one second.

Constraints discovered (apply to the real adapter):

- On macOS, CEF requires NSApp to conform to `CrAppProtocol`/`CrAppControlProtocol` (via `CefAppProtocol`). GPUI registers `GPUIApplication` as an `NSApplication` subclass and panics if NSApp is any other class, so the spike added the protocols and `isHandlingSendEvent`/`setHandlingSendEvent:` to `GPUIApplication` at runtime instead of substituting the class. `objc_getProtocol("CefAppProtocol")` returned null in the spike, so only the `Cr*` protocols were added; CEF accepted it, but conformance should be verified against the CEF version in use.
- NSApp must exist before `cef::initialize`. The spike creates it through `GPUIApplication` early; letting CEF create it yields a plain `NSApplication` and breaks GPUI.
- A macOS build needs a real `.app`: main bundle, `Contents/Frameworks` with the CEF framework, and one `<name> Helper*.app` per CEF child type. Helper processes must resolve the framework with `LibraryLoader::new(exe, helper = true)`.
- The spike disables the CEF sandbox (`no_sandbox: 1`) because it is unsigned and hand-assembled. A shippable build must keep the sandbox enabled.

Not verified: whether the page was visibly painted (no screen inspection), input, focus, IME, resize, DPI scaling, and graceful shutdown through CEF's own message loop. The spike covers embedding feasibility only.

#### Engine contract + CEF adapter + Min-style chrome (same day, later)

The spike was moved into the workspace as an optional backend, and the shell got its first Min-style chrome.

- `browser-engine` gained `initialize` / `shutdown` / `is_ready` / `pump`, `create_browser(tab_id, parent: ParentView, bounds: ViewRect)`, `resize`, and `take_events` (synchronous `BrowserEvent` queue). Both `MockBrowserEngine` (default) and `CefEngine` (`--features cef`) implement it; 2 mock tests pass.
- Default build (`cargo fmt`, `cargo check`, `cargo test`) is unchanged and needs no CEF. CEF feature build requires `CEF_PATH` at build time.
- `scripts/bundle-macos-app.py` assembles the `.app`: framework **copied** into `Contents/Frameworks` (a symlink breaks the sandboxed helper processes) plus one Helper app per child type; total ~434 MB.
- Startup order that works: load libcef (registers `Cr*` protocols) → patch `GPUIApplication` with CEF protocols (`CefAppProtocol` is created manually; libcef does not register it) and `isHandlingSendEvent`/`setHandlingSendEvent:` → create NSApp through `GPUIApplication` → `cef::initialize`.
- Helper processes exit from `main` before any AppKit/GPUI work (`CefEngine::helper_process()`); letting them continue caused the `SystemAppearance not found` crash.
- CEF run verified: bundle launched, tab 1 attached to the GPUI view, `https://example.com/` loaded with title "Example Domain" (events observed), GPU/network/storage/two renderers alive, main process stable 30 s, `SIGTERM` stopped all processes within one second.
- Chrome updated to a Min-style layout: 34 px tab band (traffic lights inset, tab pills, close buttons, "+"), 36 px toolbar with a centered 620 px address/search `Input` (gpui-component), URL-vs-search normalization on Enter. Mock and CEF backends both drive the same UI through the command queue.
- Not verified this round: visual inspection of the window, input/focus/IME inside the web view, resize/DPI sync (GPUI resize events not wired), keyboard shortcuts, per-tab persistent views (switching tabs closes and reloads the browser).

#### Min title-bar UI (same day, second pass)

Reworked the chrome after the Min Browser reference screenshots:

- One 36 px title bar holds the traffic lights, back/forward chevrons, tabs, "+" and "≡"; the separate toolbar row is gone and the web view starts directly below the title bar.
- Tabs are flat segments sharing the bar evenly (active white, inactive light gray, 1 px separators, loading titles end with "…", close button on the active tab), matching Min's tab bar.
- The address/search field replaces the tabs (Cmd+L, "≡" or a new tab) and drops a suggestion panel: session URL matches (bold URL + gray title), a search row, and a preview card. Enter navigates and returns to tab mode; Esc dismisses.
- Shortcuts bound with GPUI actions: Cmd+T, Cmd+W, Cmd+L, Cmd+R, Cmd+[, Esc. Back/reload go through new `Command::Back` / `Command::Reload` paths.
- Light Min-like palette; pages render below the title bar via the existing CEF child view (its height now starts at 36 px).
- Verified: `./scripts/verify-m0.sh` passes; mock run stable; CEF bundle run stable for 20 s with page load and helpers, `SIGTERM` cleans up all processes.
- Still open: per-tab persistent CEF views (switching reloads), resize/DPI sync, input/focus/IME inside the page, drag-to-reorder tabs, close-tab undo, favicons, tasks/command palette, history-backed suggestions.

#### Min interaction logic (same day, third pass)

Analyzed `minbrowser/min` revision `ef39979` (`js/util/keyMap.js`, `js/navbar/tabBar.js`, `js/navbar/tabEditor.js`, `js/browserUI.js`, `js/focusMode.js`) and recorded the mapping in `docs/MIN-INTERACTION.md`.

- Shortcuts now follow Min's key map: Cmd+1–8 / Cmd+9 (last) / Shift+Cmd+9 (first); Ctrl+Tab, Ctrl+Shift+Tab, Option+Cmd+←/→, Shift+Cmd+[/] for tab cycling; Shift+Cmd+T restores closed tabs from a stack; Cmd+←/→ back/forward; Cmd+R/F5 reload; Esc closes the editor or stops the load.
- Tab semantics: clicking the active tab opens the editor with select-all; middle-click closes a tab; the close button appears on hover (Min's CSS rule); `+` creates a tab in edit mode.
- Editor: empty query lists the open tabs (Min shows top sites; no history database yet); non-empty query shows matching session URLs, a search row and a preview card.
- Verified: `./scripts/verify-m0.sh` passes; mock and CEF bundle runs stable; SIGTERM cleanup clean.
- Follow-up (same day): tab drag reorder via gpui `on_drag` / `on_drop` (active tab stays selected), wheel-swipe close (>65 px, no modifiers, 900 ms debounce), Option+Shift+Cmd+←/→ tab move, and a transparent edit-mode overlay so clicking the page area dismisses the editor (CEF stays non-interactive while editing, matching Min's placeholder).
- Storage (same day): new `storage` crate with `rusqlite` (bundled), schema v1 (`PRAGMA user_version = 1`, `history` table with unique `url` and `visit_count`) and 4 unit tests. The app writes a visit when a page finishes loading and the suggestion panel now lists history first (prefix/contains via LIKE), then open tabs, then the search row and preview card.
- Verified: `./scripts/verify-m0.sh` passes (2 browser-engine + 4 storage tests); mock and CEF runs recorded `https://example.com/` with title "Example Domain" and accumulating `visit_count`; CEF run stable, `SIGTERM` cleanup clean.
- Suggestions (same day): storage schema v2 adds `history_fts` (external content + insert/update/delete triggers, rebuilt during migration) and `suggest()` now runs an FTS5 token-prefix query (bm25 with URL-prefix priority) before falling back to LIKE. The app moved suggestions into `app/src/suggestions.rs` with ordered plugins (History → OpenTabs → Search), URL de-duplication across plugins, and a preview card for the first page hit.
- Verified: `./scripts/verify-m0.sh` passes (2 browser-engine + 3 app suggestions + 6 storage tests); existing v1 databases migrate to v2 and `history_fts MATCH '"example"*'` returns rows; CEF run stable with clean `SIGTERM`.
- CSS alignment (same day): re-derived the chrome from Min's stylesheets instead of the screenshots — navbar 36 px with a 75 px traffic-light inset, tabs `flex:1` with 125/168 px minimums and no dividers, active tab 6% black over white, hover 3%, 32 px back/forward (forward only when available, disabled chevrons dimmed), borderless 16 px editor, 36 px right buttons, 40 px suggestion rows with 15 px text and a 52 px panel inset.
- Verified: `./scripts/verify-m0.sh` passes (2 + 3 + 6 tests); mock and CEF bundle runs stable; `SIGTERM` cleanup clean. Visual fidelity still needs a human look at the window.
- Tasks (same day): the shell now models Min's task groups (`Task { id, name, tabs, active }`) instead of a flat tab list. The task sheet (Shift+Cmd+E or the "≡" button) covers the window with per-task tab rows (title left, URL right), a trash button per task and a New Task bar; Cmd+N creates a task and enters edit mode, Cmd+] / Cmd+[ switch tasks, clicking a row selects that task and tab, Esc closes the sheet. The engine still hosts only the selected task's active tab (switching closes and reattaches the CEF view).
- Verified: `./scripts/verify-m0.sh` passes (2 + 3 + 6 tests); mock and CEF bundle runs stable; `SIGTERM` cleanup clean. Task interactions are not covered by automated tests.
- Task persistence (same day): storage schema v3 adds `tasks`, `tabs` (FK to tasks, cascade delete) and a `meta` table for the selected task. The app restores the workspace on launch and writes it back through a structural signature check every ~480 ms (only when tasks, order, URLs or titles changed; full replace in one transaction).
- Verified: 9 storage tests pass (workspace round-trip, replace-on-save, empty load, plus v1→v3 migration); a hand-inserted second task was restored on the next launch (`tab 10: view attached; navigating to https://niagara.example/`); mock and CEF runs stable with clean `SIGTERM`.
- Task sheet completion (same day): schema v4 adds `tasks.collapsed` and `tasks.created_at`; the sheet gained a centered 450 px task search (filters tasks and tabs), per-task collapse chevron, inline rename (Enter commits, Esc cancels via the new Esc priority), `YYYY-MM-DD` creation date (civil-from-days formatting, no new dependency), and the existing delete/New Task actions. Workspace signatures now include collapse and names, so all of it persists.
- Verified: 9 storage tests pass (workspace round-trip now covers collapse/created_at, v1→v4 migration); the live database migrated to `user_version = 4` with the new columns; mock and CEF runs stable, `SIGTERM` cleanup clean. Rename/collapse/search need a manual look.
- Menu and focus mode (same day): an always-visible "⋯" button opens a right-aligned menu (New Tab, New Task, Reload, Focus Mode, Quit) that closes on Esc; Focus Mode hides back/forward, "+" and the task button while keeping tabs, and blocks new tabs/tasks, tab restore, task switching and the task sheet with a small notice modal (Min's `focusMode.warn()` behaviour). Esc priority is now warning → menu → rename → task sheet → editor → stop.
- Verified: `./scripts/verify-m0.sh` passes (2 + 3 + 9 tests); mock and CEF bundle runs stable; `SIGTERM` cleanup clean. Menu and focus-mode interactions need a manual look.
- Bookmarks (same day): schema v5 adds a `bookmarks` table (unique URL, title, created_at). Cmd+D toggles a bookmark for the active tab (also in the menu as Bookmark This Page / Remove Bookmark), bookmarked tabs show a leading ★, and a new `BookmarkPlugin` sits between history and open tabs in the suggestion pipeline (LIKE match, newest first).
- Verified: `./scripts/verify-m0.sh` passes (2 + 4 + 10 tests, including bookmark storage and plugin ordering); the live database migrated to `user_version = 5` with the `bookmarks` table; mock and CEF runs stable, `SIGTERM` cleanup clean. Bookmark UI (★, menu label, suggestions) needs a manual look.
- Calculator and bangs (same day): `CalculatorPlugin` mirrors Min's calculator (3+ chars, arithmetic-only, recursive-descent parser with precedence/unary/right-assoc `^`, decimals and pi/e; one result row, click copies to the clipboard and flips "Click to copy" to "Copied!"). `BangPlugin` implements the offline subset `!w/!wiki/!gh/!npm/!crates/!yt/!mdn`, producing "Search X for …" rows. Plugin order is Calculator → History → Bookmark → OpenTabs → Bang → Search; `collect` now allows the URL-less calculator row and de-duplicates by title for it.
- Verified: `./scripts/verify-m0.sh` passes (2 + 6 + 10 tests, including parser precedence, exponent associativity, bang URLs and calculator/plugin ordering); mock and CEF runs stable with clean `SIGTERM`. The calculator/bang rows need a manual look.
- Result grouping was intentionally not added: Min renders a flat list, so ordering carries the priority.
- Private tabs, per-task restore and cross-task drag (same day): schema v6 adds `tabs.private`; Shift+Cmd+P and a menu item open a private tab ("⊘", excluded from history writes and suggestions), closed tabs are remembered per task (Shift+Cmd+T pops the current task's stack), and tab rows in the task sheet are draggable onto another task container (`move_tab_across` appends and fixes the source selection; an emptied source gets a fresh tab). Suggestion plugins are now actually wired (calculator → history → bookmarks → tabs → bangs → search) — the previous commit had left the 4-plugin array in place.
- Verified: `./scripts/verify-m0.sh` passes (2 + 6 + 10 tests); the live database is at `user_version = 6` with `tabs.private`; mock and CEF runs stable with clean `SIGTERM`. Private isolation, drag-between-tasks and the per-task stack need a manual look.
- Private request context (same day): `BrowserEngine::create_browser` gained a `private` flag; the CEF backend lazily creates one in-memory `RequestContext` (`cache_path` empty, `persist_session_cookies = 0`) and creates private browsers in it, so cookies/cache are isolated from the normal profile and dropped on exit. The app resolves the flag from the tab state at attach time (no command plumbing).
- Verified: `./scripts/verify-m0.sh` passes (2 + 6 + 10 tests, including the updated mock signature); forcing `tabs.private = 1` in the database and launching the CEF bundle logged `cef: in-memory private request context created` followed by a successful attach; `SIGTERM` cleanup clean. Cookie isolation itself is not observable from the log and needs a manual check.
- Closed stacks + drop position (same day): schema v7 adds `closed_tabs` (task FK, ordered, capped at 25 when pushing); the workspace signature includes the stacks, so closing/restoring a tab triggers a save, and the stacks round-trip through load/persist (verified by inserting a row, running the app, and seeing it rewritten unchanged). Dropping a dragged tab onto another task's row now inserts before that row; dropping on the section background still appends.
- Verified: `./scripts/verify-m0.sh` passes (2 + 6 + 10 tests); the database migrated to `user_version = 7`; mock and CEF runs stable. Drag/insert placement needs a manual look.
- Command palette (same day): Cmd+E or the menu opens a centered 520 px palette with a filter input; the command table (new tab/private tab/task, close tab, bookmark, reload, task sheet, focus mode, next/prev task, next/prev tab, quit) is filtered live, rows run on click and Enter runs the first match. Enter cannot execute inside the input callback (no window), so it records a pending command that the 8 ms pump executes through `window.update` + `entity.update`. Esc priority now starts with warning → menu → palette → rename → task sheet → editor → stop.
- Verified: `./scripts/verify-m0.sh` passes (2 + 6 + 10 tests); mock and CEF runs stable with clean `SIGTERM`. Palette interaction needs a manual look.
- Note: Min uses Cmd+E to open its `!` shortcut editor; this build repurposes the key for the command palette (recorded in MIN-INTERACTION).
- Settings + native menu bar (same day): settings live in the existing `meta` table (`record_history`, default on) with `get_setting`/`set_setting`/`clear_history` in storage (11 storage tests); the app restores the switch at startup and gates `record_visit` on it. Cmd+, or the menu opens a small sheet (record-history switch, history count, Clear History). `cx.set_menus` now installs a native macOS menu bar: Min-Next (Settings…, Quit), File (New/Private Tab, New Task, Bookmark, Reload, Close Tab, Command Palette, Settings…), View (Task Sheet, Focus Mode with a live checkmark rebuilt on toggle). New bindings: Cmd+, / Cmd+Q / Shift+Cmd+F.
- Verified: `./scripts/verify-m0.sh` passes (2 + 6 + 11 tests); with `record_history=false` a run left `visit_count` at 30 while the next run with `true` raised it to 31; mock and CEF runs (with the native menu installed) are stable with clean `SIGTERM`. The menu bar and settings sheet need a manual look.
- Limits: one shared private session per run (not per window/task), private downloads and site-data cleanup not implemented; settings cover history only.
- History and bookmark views (same day): typing `!history` or `!bookmarks` in the address field (Min's custom bangs in `js/searchbar/historyViewer.js` and `bookmarkManager.js`) replaces the suggestion panel with a places list — entries newest first under Min-style relative-date headings ("Just now", "A few minutes ago", "In the past hour", "Today", "Yesterday", "In the past week", "In the past month", then "Month YYYY"), title + URL rows, ★ on bookmarked history rows, a hover "×" that deletes the entry (history via the new `remove_history`, bookmarks via `remove_bookmark`), and Enter opens the first match once a filter is typed (bare `!history` / `!bookmarks` is a no-op, as in Min). Shift+Cmd+B / Shift+Cmd+H (Min's `showBookmarks` / `showHistory`) and new File-menu items open the views with the phrase pre-filled; both also appear in the command palette. Storage gained `HistoryEntry.visited_at`, `BookmarkEntry.created_at`, `list_history` / `list_bookmarks` (LIKE filter, newest first) and `remove_history`.
- Verified: `./scripts/verify-m0.sh` passes (2 + 9 + 13 tests, including view parsing, relative-date labels, heading grouping, and list/delete storage); mock and CEF bundle runs (CEF 156.0.31) are stable, `SIGTERM` cleanup clean. The panel itself needs a manual look — this session had no screen-recording/accessibility permission to drive or capture the window.
- Limits: the views show the 10 newest entries with no scrolling (Min lazily renders up to 1000); relative dates use UTC day boundaries (Min measures from local midnight); no `#tag` filtering, bookmark editor/import, or in-view Clear History button; partial bang autocomplete was still missing here (added in the next entry).
- Remaining for suggestions after this entry: network instant answers and bang autocomplete/custom bangs/frequency sorting (added in the next entry); result grouping stays intentionally undone (Min's list is flat).
- Bang autocomplete, command bangs and custom bangs (same day): typing `!` or a partial phrase lists built-in search bangs (rows titled "Search GitHub" …), command bangs (`!settings`, `!back`, `!forward`, `!newtask`, `!addbookmark`, `!clearhistory`, `!history`, `!bookmarks`) and user-defined bangs, sorted by stored usage counts (counts decay ×0.8 above 100, as in `bangsPlugin.js`) and capped at 8 rows. Clicking/Enter runs a command; search and custom bangs fill `<phrase> ` so typing continues after the space; Enter with an argument opens the bang URL directly (previously `!gh rust` + Enter searched DuckDuckGo for the literal text). Custom bangs live in `meta.custom_bangs` (Min's settings shape without the leading `!`; `%s` required, invalid entries ignored), are added/removed in the settings sheet, and usage counts live in `meta.bang_counts`; both are JSON encoded with `serde_json`. A recognized `!phrase` suppresses the "search the web" row.
- Verified: `./scripts/verify-m0.sh` passes (2 + 12 + 13 tests, including autocomplete ordering/limits, custom-bang validation and encoding, and Enter resolution); mock and CEF bundle runs (CEF 156.0.31) are stable with clean `SIGTERM`. The autocomplete panel and the settings editor need a manual look.
- Limits: no DuckDuckGo remote autocomplete or network instant answers; only the eight command bangs above (task, screenshot, bookmark import/export and content-blocking bangs are not ported); custom bangs use the phrase as their snippet and have no editor beyond add/remove (the sheet lists at most 8); `!clearhistory` does not ask for confirmation, matching the settings Clear History button.
- Find in page (same day): the engine contract gained `find(tab, query, forward, find_next)` / `stop_finding(tab, keep_selection)` and `BrowserEvent::FindResult { count, active }`. The CEF client now installs a FindHandler and forwards only `final_update` results; the mock counts case-insensitive matches over its title + URL (3 engine tests). Cmd+F, Edit → Find and the command palette open a Min-style bar (`css/findinpage.css`: 36 px row, "Search in Page" field, "n of m matches", ↑/↓, ×); Enter/Shift+Enter step through matches. Esc priority is now warning → menu → palette → find → rename → task sheet → editor → stop, and the bar closes on tab/task switches, new tabs/tasks, navigation, reload/back/forward, palette/settings and place views; the pump hands focus back to the page afterwards. Chromium reports active ordinal 0 for a fresh search, so the counter displays at least "1 of N".
- Verified: `./scripts/verify-m0.sh` passes (3 + 12 + 13 tests). A temporary CEF probe loaded a `data:` page, found "Niagara" (count 2) and, after a next step, active 1, with final updates observed; a clean bundle run afterwards loaded `https://example.com/` ("Example Domain") and `SIGTERM` cleanup was clean. The bar itself is a GPUI overlay and needs a manual look.
- Limits: Cmd+Enter "follow link"/activate-selection and Min's PDF-viewer find path are not ported; the bar overlays the page with the same visual caveat as the search panel (CEF painting above GPUI content is still unverified).
- Page zoom and build script (same day): the engine contract gained `set_zoom_level(tab, level)` (Chromium logarithmic level; the app keeps the linear factor). Tabs carry Min's `zoomFactor` (0.5–3.0 in ±0.2 steps, reset 1.0), Cmd+= / Shift+Cmd+= / Cmd+- / Cmd+0, the View menu (Zoom In/Out/Actual Size) and the palette all drive it, and the factor is re-applied whenever a tab's view is recreated on a switch. `scripts/build-macos-app.sh` wraps the build: mock binary by default, `--cef` builds and bundles `target/bundle/min-next-app.app`, `--release`, `--run`, `--verify`.
- Verified: `./scripts/verify-m0.sh` passes (4 + 14 + 13 tests, including zoom clamp/step and Chromium level math); mock and CEF bundle runs are stable with clean `SIGTERM`. Page scaling itself was not visually inspected; the CEF call is a single `CefBrowserHost::SetZoomLevel`.
- Limits: no Cmd+scroll zoom gesture or on-screen zoom indicator; zoom is per tab and not persisted across launches (Min also keeps it in memory).
- Blank start, editor focus and Min Next name (same day): the default tab is now empty instead of `https://example.com/`, and a blank tab starts in the address editor with the input focused (Min's new-tab behaviour). The engine gained `set_focus(tab, focused)`; opening the address editor, find bar, palette, settings or task sheet releases the page focus (`CefBrowserHost::SetFocus(false)`), while committing, dismissing, navigating or restoring a tab hands it back, so keystrokes reach the GPUI field instead of the native view. File → Open Location was added (native Cmd+L equivalent, works while the page has focus). The window title, app menu, Quit labels and bundle `CFBundleName`/`CFBundleDisplayName` are now "Min Next"; the bundle folder is `Min Next.app` while the executable stays `min-next-app` for CEF helper lookup. Debug builds accept `MIN_NEXT_SCRIPT` (`cmd-l`, `type:…`, `focus-location`, `sleep:ms`, `quit`) to drive the compiled app from a script.
- Verified: `./scripts/verify-m0.sh` passes (5 + 15 + 13 tests, including script parsing and mock focus). Scripted runs (`RUST_LOG=debug`) on both the mock binary and the CEF bundle showed `type:niagara` updating the address value, Enter navigating to `https://duckduckgo.com/?q=niagara`, and the CEF page reporting "niagara at DuckDuckGo"; `focus-location;type:qq;enter` worked in the bundle too; `quit` exits cleanly.
- Limits: physical Cmd+L while the page is focused depends on the native menu key equivalent (manual look needed); other GPUI shortcuts that are not in a menu (Cmd+1–9, Ctrl+Tab, Option+arrows) still cannot fire while a native CEF view holds first responder.
- First-responder handoff and live shortcuts (same day, follow-up): the release side now actually moves AppKit's first responder. Opening the address editor, find bar, palette, settings or task sheet calls `makeFirstResponder:` on GPUI's own `NSView` (new `appkit::focus_host_view`), and a browser attached while the editor is open gets the same treatment; committing/dismissing hands keyboard input back by `CefBrowserHost::SetFocus(true)`, which Chromium turns into `makeFirstResponder:` on `RenderWidgetHostViewCocoa`. The shell keeps a `content_focus` handle, tracked by the root view, and focuses it whenever the page owns input: key bindings are matched against the focused node, so with no GPUI focus at all a `⌘` key sat unseen in GPUI's pending-input queue until the next key press (Cmd+T/Cmd+L did nothing right after Enter). The find bar's extra `window.blur` and the `find_focused` flag are gone; the `SetPageFocus` and attach paths log the resulting responder class at debug level.
- Verified: `./scripts/verify-m0.sh` passes (5 + 15 + 13 tests). Mock scripted run (`MIN_NEXT_SCRIPT="type:example.com;enter;sleep:1200;cmd-t;cmd-l;type:zzz;quit"`, `RUST_LOG=debug`): after Enter, Cmd+T dispatched immediately (`dispatched "cmd-t": true`, a second tab was created) and Cmd+L reopened the editor with `zzz` replacing the selected URL. CEF bundle scripted run (`type:example.com;enter;…;cmd-l;type:zzz`): attach with the editor open logged `focus: attach (editor true) → NSKVONotifying_GPUIView`, Enter logged `focus: page → NSKVONotifying_RenderWidgetHostViewCocoa`, Cmd+L logged `focus: host UI → NSKVONotifying_GPUIView` and `typed "zzz"; address value "zzz"; mode Search`; example.com loaded ("Example Domain") and quit exited cleanly.
- Limits: the script dispatches keystrokes through GPUI, so physical key events and IME inside the page are still not exercised; Ctrl+Tab, Option+arrows and Esc while the page has first responder go to the page, not to GPUI (only ⌘ key equivalents reach the window first).
- Network instant answers (same day): `crates/app/src/instant.rs` ports Min's `instantAnswerPlugin.js` against the DuckDuckGo instant-answer API (`t=min-next`, `skip_disambig=1&no_redirect=1`, 4 s timeout, via `ureq` 3 with rustls/ring and compiled-in webpki roots — the workspace's first HTTP dependency). Editor edits longer than three characters that are not URLs and do not start with `!` bump a generation counter and debounce 180 ms on the background executor; the request only runs when that generation is still current, so stale responses are dropped, and private tabs never send one (Min's trigger). The parser prefers `AbstractText`/`Abstract` (title = `Heading`), then a string `Answer` (tags stripped), then the first `RelatedTopic` (anchor text as title, `duckduckgo.com/Entity` links mapped to `wikipedia.org/wiki/Entity`), falling back to a DuckDuckGo search URL. The card renders above the suggestion rows with the answer title, a two-line-clamped description and a "Results from DuckDuckGo" label; clicking opens the answer URL, Enter still submits the typed text.
- Verified: `./scripts/verify-m0.sh` passes (5 + 20 + 13 tests, including five parser/URL-detection tests). Scripted runs (`focus-location;type:niagara;sleep:4000;quit`, `RUST_LOG=debug`) on both the mock binary and the CEF bundle logged `instant answer for "niagara": Niagara Falls` about a second after typing stopped; empty or failed responses log `none`.
- Limits: the card's layout is unverified (no screen capture); no thumbnail image, no colour/currency formatters, no disambiguation rows (only the first related topic) and no suggested-site autocompletion; `ureq` does not read the macOS system proxy or CEF's network settings, so proxied setups may see direct requests; the request assumes DuckDuckGo because this build has no search-engine setting.
- Remote search completions and task command bangs (same day): `crates/app/src/remote.rs` holds the shared ureq GET (moved out of `instant.rs`) and fetches DuckDuckGo's `ac.duckduckgo.com` completions (`type=list`, at most eight parsed). The panel shows up to three of them only while the local plugins produced at most three rows, deduplicated by URL, and only for non-empty, non-`!`, non-private editor text (Min's `searchSuggestionsPlugin.js` trigger); the request uses a 150 ms debounce/generation guard like instant answers. Four argument-taking command bangs from `customBangs.js` are wired through a new `BangResolution::RunArg` and a pump-side `pending_arg_bang`: `!task <name|number>` switches task (empty opens the task sheet), `!movetotask <name>` moves the active tab and creates the task when nothing matches, `!closetask [name|number]` closes a task (current by default) and `!nametask <name>` renames it. Their autocomplete rows now fill `!task ` instead of running; `!task`/`!movetotask` then list the other tasks (plus a "New task" row for an unmatched `!movetotask` name) and clicking a row switches/moves. The dev script's `type:` step maps a space to the `space` key so arguments can be scripted.
- Verified: `./scripts/verify-m0.sh` passes (5 + 24 + 13 tests, including suggestion parsing and `RunArg`/fill autocomplete). A scripted mock run typed `niagara`, logged `remote suggestions for "niagara": 8 row(s)` (three shown) plus the instant answer, then `cmd-n` + `!task 1` logged `tasks: switch to 0 (Task 1)`, `!nametask Work` renamed it, and `!movetotask Reading` logged `tasks: move tab to new task 1 (Reading)`. The saved workspace then held Work, Task 2 and Reading, with the niagara tab in Reading and `selected_task=3`; a second run's `!closetask Task 2` removed that task and kept the selection. The task rows and remote rows need a manual look.
- Limits: task rows show names only (Min sorts by last activity and shows relative dates) and cap at 8; Min's 600 ms task-sheet flash after moving is not shown; remote rows do not distinguish site from search suggestions and are DuckDuckGo-only; `!newtask` does not take a name (Min names the new task).
- Full screen, focus-mode notice and global action dispatch (same day): View gained Toggle Full Screen (Min's ⌃⌘F accelerator, also a palette row) backed by `Window::toggle_fullscreen`. Entering focus mode now shows Min's explanation dialog text (`showFocusModeDialog1`) in the existing warning modal, and blocked actions reuse it. While verifying this, the root handlers proved fragile: key bindings match globally but actions dispatch along the focused node's path, and the root's tracked focus node only exists in frames that painted it, so after a focus-mode toggle Esc/⌘T/⌘E all fell through. The handlers moved from the root `div.on_action` chain to `App::on_action` global listeners registered once in `Shell::new` (`register_actions`); each listener defers to the next foreground window update, since re-entering the window during dispatch is not allowed, and runs regardless of the focus path. The move also wired four actions that had no handler at all: ⌘E palette, ⌘, settings, ⇧⌘F focus mode and ⌘Q quit (key bindings and native menu items).
- Verified: `./scripts/verify-m0.sh` passes (5 + 24 + 13 tests). Scripted mock and CEF bundle runs: ⇧⌘F logged `focus mode: true`, Esc closed the dialog, ⌘T then logged `focus mode: blocked an action`, ⌘E/⌘, dispatched true, ⌃⌘F logged `window: toggle fullscreen`, and ⌘Q exited before the script's own `quit`; find Esc and `!task Reading` still worked in the same build. Fullscreen state and the dialog's look were not visually inspected.
- Limits: global listeners act on the whole app (only one window exists); fullscreen is the native macOS `toggleFullScreen` with no custom UI; the focus-mode dialog is a GPUI modal rather than Min's system message box, with the same text.
- Reader view (same day): the engine gained `execute_script(tab, code)` (mock records per-tab scripts; CEF calls `Frame::execute_java_script`), and the client's display handler now logs `on_console_message` at debug level for diagnostics. `crates/app/src/reader.rs` injects a self-contained extractor instead of Min's `min://reader` page: it clones the body, drops script/style/nav/header/footer/aside/form/iframes and aria-hidden nodes, scores ancestors of paragraphs ≥25 chars (four levels up), keeps the densest container, and bails out under 400 article characters. On success it removes the page's stylesheets and replaces the document with a 700 px serif column (images/tables/code styled); `console.log('min-next-reader: …')` reports start/ok/failure. Toggle: ⇧⌘R (`toggleReaderView`), View → Reader View and the palette; state is a per-tab set, a second press reloads, and a load clears the flag.
- Verified: `./scripts/verify-m0.sh` passes (6 + 25 + 13 tests, including mock script recording and script-marker sanity). A local article served over `http://127.0.0.1:8765/` loaded ("The Niagara Article") in the CEF bundle; ⇧⌘R logged `reader: injecting into tab 1`, `page console: min-next-reader: start … ready=complete len=839` and `ok chars=748 title="Understanding Niagara Falls"`; a second ⇧⌘R logged `leaving tab 1`, reloaded and raised `LoadFinished`. The reader layout itself was not visually inspected.
- Limits: no `readerDecision` auto-entry/domain preferences, byline, print or font controls; extraction is heuristic (not full Readability) and keeps the container's markup; replacing the document means the reader page has no own history (reload/⌘R restores the original); a restored tab that is still loading can abort a scripted re-navigation (`ERR_ABORTED`), which delayed one test run but not the reader path.
- Downloads (same day): the CEF client installs a DownloadHandler (`can_download` allows, `on_before_download` picks `~/Downloads/<name>` with " (n)" on collisions via `unique_download_path`, `on_download_updated` forwards progress) and the engine exposes `BrowserEvent::Download(DownloadEvent)` (url/file/mime/received/total/complete/canceled/interrupted). The app folds events into `DownloadEntry` rows whose state only moves forward (active → done/failed), logs `download: name -> path` / `download: completed name`, and opens the panel when a download starts. UI: a title-bar "⤓ n" indicator appears while downloads exist; File → Downloads (⇧⌘J), the palette and the indicator toggle a right-aligned panel with name, progress text (`format_size` follows Min's 900-byte unit switch), a progress bar while active, click-to-open for completed files, "⌕" to reveal in Finder and "×" to drop a failed row; Clear/close remove finished items, as Min does when its bar hides.
- Verified: `./scripts/verify-m0.sh` passes (6 + 27 + 13 tests, including size formatting and status strings). In the CEF bundle a 3 MB `sample.bin` served over local HTTP was saved to `~/Downloads/sample.bin` (`download: …`, `download: completed …`); a second run saved `sample (1).bin`; ⇧⌘J dispatched true. The test files were deleted afterwards.
- Limits: no cancel/pause/resume, save dialog, drag-out or Min's two-minute auto-hide; the target is fixed to `~/Downloads`; the panel itself needs a manual look and shares the overlay-over-CEF visibility caveat.
- Bookmark tags (same day): storage schema v8 adds `bookmarks.tags` (JSON array, default `[]`); `add_bookmark` merges tags case-insensitively, `set_bookmark_tags` replaces them, `list_bookmarks` takes tag prefixes (every prefix must match one tag, filtered in Rust over a 500-row window) and `all_tags` ranks distinct tags by count. `!addbookmark a #b` uses the argument-bang path (AddBookmark now takes an argument; its autocomplete fills) and adds/merges tags. `!bookmarks` strips `#tag` words from the filter (`parse_tag_filter`, `parse_tags`), shows selected chips (click removes) and ranked suggestions when the text filter is empty (click appends), renders up to three tags per row, and a ✎ button opens an inline editor (`bookmarkEditor.js`): read-only title/URL, removable/addable tag chips (top five suggestions), an add-tag input (Enter), Save (`set_bookmark_tags`) and Delete (`remove_bookmark`); Esc closes the editor first and the address field regains focus on the next tick.
- Verified: `./scripts/verify-m0.sh` passes (6 + 29 + 15 tests, including v7→v8 migration, tag merge/filter/ranking, tag parsing and view filtering). A scripted mock run navigated to `https://niagara.example/`, ran `!addbookmark reading #later` and `!bookmarks #read`; the database migrated to `user_version = 8`, the bookmark stored `["reading","later"]`, and the view rendered without errors.
- Limits: tag rename/delete-group menus and bookmark import are not ported; the editor edits tags only (titles stay as saved) and saves on ✓ instead of toggling immediately; suggestions come from global tag frequency rather than same-site tags; the editor and chips need a manual look.
- Command palette arrow selection (same day): the palette keeps a `palette_selected` row (reset on open and on every query change, clamped when the list shrinks) and `move_selection` wraps with Up/Down; `up`/`down` bindings dispatch `PaletteUp`/`PaletteDown` actions that are ignored unless the palette is open, Enter (and the palette's own pending command) runs the selected row instead of the first, and the highlighted row gets a background. `run_palette` logs `palette: run <label>` at debug level.
- Verified: `./scripts/verify-m0.sh` passes (6 + 30 + 15 tests, including arrow wrapping/clamping). A scripted mock run opened the palette, typed `zoom`, pressed ↓ then Enter (logged `palette: run Zoom Out`), reopened it and pressed ↓↓ (wrapped back to the first row) then Enter (logged `palette: run Zoom In`). The highlight itself needs a manual look.
- Limits: no grouping and no scroll-follow when the selection moves past the visible panel; Up/Down are consumed by the palette action while closed (the action no-ops, single-line fields do not use them).
- Saved passwords (same day): storage schema v9 adds `passwords(origin, username, created_at)` (unique pair) for metadata only; secrets live in the login Keychain via the `security` CLI (`add-generic-password -U … -w` with the secret fed twice over stdin, `find-generic-password -w`, delete on removal). CEF gained a request handler that cancels `https://minnextpass.invalid/q/<base64>` navigations — an https pseudo-host, because an unknown scheme is treated as an external protocol and blocked without a gesture — and emits `BrowserEvent::CustomUrl { frame_url, url }`; the browser derives the origin from the frame URL, so a page cannot claim another origin. Every non-private http(s) load injects `password.rs`'s script (guarded by `window.__minNextPass`): it requests autofill when a visible password field exists (the host replies with `window.minNextPassAutofill([…])` for that origin only), hooks form submits and shows an in-page "Save password for host?" bar whose Save sends a capture query. The viewer (Settings → Saved Passwords or the palette) lists origin/username, deletes from SQLite and the Keychain, and Esc closes it. A debug-script `eval:<base64>` step runs page JS for verification.
- Verified: `./scripts/verify-m0.sh` passes (6 + 33 + 17 tests, including v8→v9 migration, password metadata and origin/query parsing). In the CEF bundle a local login form was filled and submitted via `eval:`, the save bar's button clicked, logging `passwords: saved login for http://127.0.0.1:8765`; `security find-generic-password` returned the secret and SQLite held the metadata (`user_version = 9`). After ⌘R the page logged `min-next-pass: autofilled 127.0.0.1:8765` and `autofill-check:alice/s3cret`. The test entry was removed from both stores afterwards.
- Limits: main-frame forms only (no subframes), no HTTP basic-auth dialog, no per-site never-save, no external managers (Bitwarden/1Password), no editing or revealing saved passwords; Keychain calls run on the UI thread and a locked keychain may prompt; the in-page bar can be blocked by strict CSP and its look (with the viewer) is unverified.
- Source split (same day): `main.rs` (3877 lines), `suggestions.rs` (1155) and `storage/lib.rs` (1034) were reorganised into feature modules with no intended behavior change. The app now keeps startup/pump in `main.rs`, feature modules in `types/platform/shell/editor/tabs/tasks/chrome/render/search_panel/task_sheet/find/palette/settings/menu`, and `suggestions/` as `mod/plugins/bangs/calculator/places/tests`; storage keeps its API in `lib.rs` with `schema.rs` and `tests.rs`. The largest file is now `storage/src/lib.rs` at 521 lines (`cef_backend.rs` 509, `search_panel.rs` 483). `verify-m0.sh` starts with a 750-line guard over `crates/**/*.rs`.
- Verified: `./scripts/verify-m0.sh` passes (3 + 12 + 13 tests, including the new size guard); mock and CEF bundle runs are stable with clean `SIGTERM`. Behavior was not re-verified beyond the existing tests and smoke runs.

### 2026-10-27 — macOS (arm64), Rust 1.99.0, `gpui-kit` 0.8.1

- `cargo fmt --all -- --check` — pass
- `cargo check --workspace` — pass (gpui-kit 0.8.1, ~75 s cold)
- `cargo test --workspace` — pass (2 tests in `browser-engine`, 0 in `app`)
- `cargo run -p min-rust-app` — window opens and renders the GPUI Kit shell

(The package was recorded under the name `min-rust-app` at the time; its manifest name is `min-next-app`.)

## Required commands

- [x] `cargo fmt --all -- --check`
- [x] `cargo check --workspace`
- [x] `cargo test --workspace`
- [x] `cargo run -p min-next-app` (macOS)
- [ ] Visually confirm the shell window on `gpui-kit` 0.11 (title bar, traffic lights, address-bar row)
- [ ] `cargo run -p min-next-app` (Windows)
- [ ] `cargo run -p min-next-app` (Linux)
- [ ] CI workflow running `fmt` / `check` / `test` on macOS, Windows and Linux (none exists)
- [x] CEF upstream `cefsimple` smoke test (macOS arm64, 2026-11-26; page content not visually inspected)
- [x] GPUI Kit + CEF same-window integration spike on macOS (child view, page load 200; visual/input unchecked)
- [x] Move the spike into `browser-engine` behind the `cef` feature (macOS; page load verified)
- [x] Min-style chrome: single title bar, flat tabs, on-demand address/search field with suggestions (active tab only)
- [ ] Visually confirm the embedded CEF view inside the GPUI window
- [x] Focus handoff: GPUI editors and the page swap AppKit first responder, and ⌘ shortcuts dispatch while the page is focused (macOS, 2026-11-26; verified through debug logs, not visual)
- [ ] Validate typing, IME, scrolling, resize and DPI for the embedded view
- [ ] Keep one persistent CEF view per tab (switching currently reloads)
- [ ] Wire window resize/DPI to the embedded view
- [x] Drag-to-reorder tabs and wheel-swipe close
- [x] Restore closed tab (Shift+Cmd+T) and Min-compatible tab shortcuts
- [x] Min tab semantics: active-tab click edits, middle-click closes, hover close button
- [ ] Repeat build/run on Windows
- [ ] Repeat build/run on Linux

Windows and Linux have not been built or run on any machine so far. A passing CI run would not be a substitute for CEF graphics integration.

## What is implemented

### Shell (`crates/app`)

- Window: 1120×760, minimum 560×360, centered.
- Tab band: 34 px; macOS transparent title bar with traffic lights at (14, 10), 84 px left inset, drag region; tab pills (title + close), "+" button; loading titles end with "…".
- Toolbar: 36 px; centered 620 px address/search field backed by `gpui_kit::component::input::InputState`; Enter normalizes to a URL or a DuckDuckGo search.
- Tabs live in the UI (`Vec<TabInfo>`); the engine hosts only the active tab. Switching tabs closes the old CEF view and recreates the new one.
- `src/appkit.rs` (macOS): patches GPUI's `GPUIApplication` with CEF's protocols, creates NSApp through it, and moves AppKit first responder between GPUI's view and the CEF browser view.
- Keyboard focus: GPUI text fields take first responder from the CEF view when they open; the root keeps a `content_focus` handle so ⌘ bindings dispatch while the page owns input.
- Implemented since this line was first written: Min-style single title bar, on-demand address/search editor with plugins, tasks, private tabs, command palette, focus mode, settings, bookmarks, `!history`/`!bookmarks`, bang autocomplete/custom bangs, find bar and native menus.
- Code layout: `main.rs` keeps startup/pump; per-feature modules are listed in `DEVELOPMENT.md` ("Source layout") and must stay at or below 750 lines.
- Not present: favicons, theme switching, tab close animation, persistent CEF views per tab, download manager.

### Engine contract (`crates/browser-engine`)

| Item                                                   | State                                                                    |
| ------------------------------------------------------ | ------------------------------------------------------------------------ |
| `TabId`, `NavigationState`, `BrowserEvent`             | Events are delivered through `take_events()` after `pump()`              |
| `BrowserError`                                         | `UnknownTab`, `NotInitialized`, `NotImplemented`, `Startup`              |
| `ParentView`, `ViewRect`                               | Host view handle (macOS `NSView*`) and DIP rect                          |
| `BrowserEngine` trait                                  | lifecycle, `pump`, `create_browser(parent, bounds)`, navigation, `find` / `stop_finding`, `set_zoom_level`, `set_focus`, `resize`, `take_events` |
| `MockBrowserEngine`                                    | In-memory; default backend; synthetic `FindResult` counts over title + URL |
| `CefEngine` (`--features cef`, macOS)                  | CEF backend: child view, events, navigation, find handler, close, shutdown |

Mock behaviour to keep in mind when wiring real code against it:

- `create_browser` ignores `parent`/`bounds` and inserts a tab at `about:blank` / "New Tab"; calling it twice for the same id is a no-op.
- `navigate` sets `url`, `title`, emits `NavigationChanged` (loading), then `LoadFinished` and a settled `NavigationChanged`.
- `go_back`, `go_forward`, `reload` return `NotImplemented`.
- `find` counts case-insensitive matches in the mock's title + URL and emits `FindResult` immediately; `stop_finding` only validates the tab.
- `set_zoom_level` records the level per tab (readable through `zoom_level(tab)` for tests); closing the tab drops it.
- `set_focus` only validates the tab in the mock; CEF forwards it to `CefBrowserHost::SetFocus`.
- Any call for an unknown tab returns `UnknownTab`.

Not in the contract yet (see `TECHNICAL_DESIGN.md` §5.1 and §4.6):

- Explicit key / mouse / wheel forwarding (native subview path relies on AppKit; unverified).
- Per-tab persistent views (hide/show instead of close/recreate).
- View resize/DPI sync on window resize.
- Profile and multi-window lifecycle.

## Decision gate

M0 is complete only after the GPUI Kit app and CEF browser surface are integrated and the platform-specific lifecycle tests pass. A GPUI Kit shell plus a mocked engine is scaffolding, not a completed browser integration.

The UI dependency is `gpui-kit` (locked at 0.11.0). Do not reintroduce `gpui-ce` / `gpui_ce_platform` or a second GPUI runtime.
