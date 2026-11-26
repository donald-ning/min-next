# Development setup

## Required toolchain

- Rust via `rustup`. `rust-toolchain.toml` pins the `stable` channel with the `rustfmt` and `clippy` components, so `rustup` installs the right toolchain automatically inside the repository.
- Git
- Platform-native build prerequisites:
  - macOS: Xcode Command Line Tools; Xcode is recommended for native Apple toolchain integration.
  - Windows: Visual Studio Build Tools with MSVC and Windows SDK.
  - Linux: a C/C++ compiler, CMake, Ninja, and the desktop libraries required by GPUI and CEF.

Last verified: macOS (arm64), `stable` = Rust 1.100.0, 2026-11-26. Windows and Linux have not been built.

## Commands

```sh
./scripts/verify-m0.sh      # size guard + the three checks below, in order
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
cargo run -p min-next-app   # opens the GPUI shell
cargo clippy --workspace    # optional; not part of verify-m0.sh
./scripts/build-macos-app.sh [--cef] [--release] [--run] [--verify]
./scripts/package-dmg.sh [--app <path>] [--out <path>]
```

`build-macos-app.sh` is the one-stop build: mock binary by default, `--cef` adds the CEF feature and assembles `target/bundle/Min Next.app`, `--release` switches the profile, `--run` launches (mock: `exec` the binary, CEF: `open` the bundle), and `--verify` runs `verify-m0.sh` first.

`package-dmg.sh` wraps an existing bundle in a compressed (UDZO) image with an `/Applications` symlink, defaulting to `target/dmg/Min-Next-<version>-macos-<arch>.dmg`; it runs `hdiutil verify` and prints the SHA-256. The image is not code-signed or notarized, so Gatekeeper warns on other machines. A distribution build is:

```sh
./scripts/build-macos-app.sh --cef --release
./scripts/package-dmg.sh
```

`verify-m0.sh` first rejects any `crates/**/*.rs` file above 750 lines, then runs fmt, check and test. Keep features in their own modules instead of growing a file past the limit.

`crates/app` is the package `min-next-app`; `-p min-next-app` is the correct selector. A first `verify-m0.sh` run compiles the whole GPUI dependency tree (about four minutes, measured once on the arm64 Mac used for verification); later runs are incremental.

## Source layout

`crates/app/src/main.rs` is the crate root: module declarations, the `actions!` list, the `Shell` struct fields and `main()` (startup + the 8 ms pump). Shell methods are split by feature and marked `pub(crate)` so sibling modules can call them:

| Module | Contents |
| --- | --- |
| `types.rs` | constants, `Command`, `Mode`, `TabInfo`, `Task`, `DraggedTab`, date helpers |
| `platform.rs` | window options, engine construction, view placement |
| `icon.rs` | macOS dock icon for unbundled runs (Info.plist covers bundles) |
| `shell.rs` | `Shell::new`, global action listeners (`register_actions`), state accessors, workspace signature/persistence |
| `editor.rs` | address/search Enter, bangs, `commit_location`, Esc dispatch |
| `tabs.rs` / `tasks.rs` | tab lifecycle/reorder and task operations |
| `newtab.rs` | new-tab page: task name and top sites from history |
| `favicons.rs` | CEF favicon URLs → background fetch → per-origin image cache |
| `theme.rs` | light/dark palettes, system appearance sync and gpui-component theme switching |
| `view_runtime.rs` | per-tab CEF view lifetime: lazy create, `set_visible` switching, pending URLs, resize |
| `chrome.rs` / `render.rs` | title bar and the root view layout |
| `search_panel.rs` | suggestion panel, bang autocomplete, `!history`/`!bookmarks` |
| `instant.rs` | DuckDuckGo instant-answer fetch/parse and the generation-guarded request |
| `reader.rs` | reader-view extraction script, per-tab reader state and toggle |
| `downloads.rs` | download events, panel, size formatting and open/reveal actions |
| `bookmarks.rs` | `#tag` filter chips and the inline bookmark tag editor |
| `password.rs` | login capture/autofill script, Keychain helpers and the viewer panel |
| `remote.rs` | shared ureq GET, DuckDuckGo autocomplete fetch/parse and its debounced request |
| `task_sheet.rs` | full-window task sheet |
| `host_keys.rs` | dispatches CEF-forwarded host shortcuts through the GPUI keymap |
| `find.rs` / `palette.rs` / `settings.rs` / `menu.rs` | find bar, palette, settings sheet, menus/focus mode |
| `suggestions/` | `mod` (types/collect), `plugins`, `bangs`, `calculator`, `places`, `tests` |

`crates/storage` keeps the API in `lib.rs`, schema constants/migrations/helpers in `schema.rs` and unit tests in `tests.rs`. `browser-engine` keeps the contract/mock in `lib.rs` and the CEF-to-GPUI key whitelist in `shortcut.rs`; the CEF backend is `cef_backend/{mod,handlers,platform_view}.rs` (`mod` = engine/client/lifecycle, `handlers` = CEF callbacks, `platform_view` = NSView hide/show/frame via objc2).

Tests live in all three crates: 10 in `browser-engine` (mock contract incl. synthetic find, zoom/visibility/navigation counters, page focus and script recording; shortcut whitelist mapping, repeat/page-key rejection and unique tokens), 47 in `app` (`suggestions`: plugins, places views, calculator parser, bang autocomplete/custom bangs/resolution incl. task `RunArg`; zoom step/level math; script parsing; instant-answer parsing and URL detection; remote suggestion parsing; reader script markers; download size/status; tag filters; palette selection; password origins/query/script; `ViewRuntime` lazy create, hidden-tab navigation, single pending URL, close, resize and LRU eviction; new-tab host/color helpers; dark-palette selection; favicon format detection (magic beats MIME), URL resolution, origin keys and data URLs; every forwarded host token parsed by GPUI) and 18 in `storage` (schema migrations incl. v7→v8 and v8→v9, workspace round-trip, history/bookmark listing, top-site ranking, tag merge/filter/ranking, password metadata).

## Updating dependencies

Direct dependencies are declared in `[workspace.dependencies]` (`Cargo.toml`) and inherited by the crates with `.workspace = true`; `gpui-kit` is declared in `crates/app/Cargo.toml`.

```sh
cargo search gpui-kit --limit 1   # latest published version of one crate
cargo update                      # move Cargo.lock to the latest compatible versions
./scripts/verify-m0.sh            # re-verify
cargo run -p min-next-app         # confirm the window still opens
```

`cargo update` only moves within the semver ranges of the manifests. Packages it prints as `Unchanged X (available: Y)` are held back by another crate's requirement and cannot be bumped without changing that crate. Last refreshed 2026-11-26: `gpui-kit` 0.11.0, `anyhow` 1.0.105, `thiserror` 2.0.21, `tracing` 0.1.44, `tracing-subscriber` 0.3.23, `serde` 1.0.229, `serde_json` 1.0.154, `ureq` 3.5.2 (rustls/ring, gzip, webpki roots; no cookies), `url` 2.5.9, `base64` 0.22.1.

A GPUI / GPUI Kit bump is a UI change, not just a dependency change: re-run the app and check the window after it.

## Logging

The app initializes `tracing` with an `EnvFilter` that reads `RUST_LOG` and falls back to `info`:

```sh
cargo run -p min-next-app
RUST_LOG=debug cargo run -p min-next-app
```

Launched bare from `target/debug`, the binary logs `system notifications disabled: not running from an app bundle` on macOS. This is informational; an app bundle is a packaging-stage concern.

## Scripted verification

Debug builds accept `MIN_NEXT_SCRIPT`, a `;`-separated step list executed ~240 ms apart through the real window. Release builds ignore it unless `MIN_NEXT_ALLOW_SCRIPT=1` is also set (packaged-app diagnostics):

| Step | Meaning |
| --- | --- |
| `cmd-l`, `cmd-shift-p b`, `enter` | bare tokens are dispatched as keystrokes |
| `type:niagara` | inserts text one character at a time |
| `focus-location` | runs the same code path as clicking the active tab |
| `sleep:1500` | waits before the next step |
| `quit` | closes the app |

```sh
MIN_NEXT_SCRIPT="type:niagara;enter;sleep:4000;quit" RUST_LOG=debug cargo run -p min-next-app
MIN_NEXT_SCRIPT="focus-location;type:niagara;enter;sleep:4000;quit" \
    RUST_LOG=debug "./target/bundle/Min Next.app/Contents/MacOS/min-next-app"
```

Each step is logged as `[script] …`; the Type step also reports the address field value and the current mode. This is how the address-editor path is verified without macOS accessibility permissions.

`MIN_NEXT_APPEARANCE=dark` (or `light`) forces the app palette for diagnostics; normally the palette follows the macOS appearance and `theme: dark|light` is logged on each change.

`MIN_NEXT_LOG_STACK=1` logs the window's view stack and both hit-test modes once a CEF view attaches. It works in release builds too, so a packaged `.app` can be checked without the debug-only script:

```sh
MIN_NEXT_LOG_STACK=1 RUST_LOG=info "/Applications/Min Next.app/Contents/MacOS/min-next-app"
# page stack: [0] CefBrowserHostView … / [1] GPUIView …
# page hit-test: relaxed page=<nil> content=WebContentsViewCocoa; captured page=GPUIView chrome=GPUIView
```

## Benchmarks

`scripts/benchmark-macos.sh` launches a packaged build, measures wall time until the first `view attached` log line, and sums RSS of the main process and its CEF helpers after a settle period:

```sh
./scripts/build-macos-app.sh --cef --release
./scripts/benchmark-macos.sh --settle 6
```

The app restores its saved workspace, so keep the tab set identical between runs. The script reports one run; it does not compare against Min/Electron unless those are measured the same way.

## App icon

`assets/icons/min-next.svg` is the 1024 px master (as is `min-next-light.svg`): scheme C "glass" on the Big Sur grid (824 px squircle, 185 px radius) — a deep navy-to-electric-blue diagonal gradient (`#062a63` → `#0a5fc9` → `#123a9e`) with a cyan glow from the upper left, holding one frosted glass panel (the tab band as a single sheet): two nested tabs receding in opacity and two content bars, all in translucent white with bright rims. `min-next-light.svg` keeps the same geometry as a light surface (pale blue-white body, solid blue active tab) for Light mode. Both PNG sets (16–1024), the `.icns` files and the copies inside `AppAssets.xcassets` are generated and committed, so `cargo build` never needs a rasterizer:

```sh
./scripts/generate-icons.sh   # rsvg-convert (brew install librsvg) + iconutil
```

- Bundled app: `scripts/bundle-macos-app.py` compiles `assets/icons/AppAssets.xcassets` with `actool` into `Contents/Resources/Assets.car` (plus `AppIcon.icns`) and sets `CFBundleIconFile = AppIcon` and `CFBundleIconName = AppIcon` on the main app only; the `LSUIElement` helpers keep the default. Finder/Get Info read the classic ten slots in `AppIcon`, and `CFBundleIconName` lets the Dock pick a light or dark rendition from the image sets.
- Why the catalog is split: on the Xcode 27 / macOS 27 toolchain used here, `actool` **drops** an appearance slot that shares an imageset with another size, and it reports that only as an "unassigned children" warning while exiting 0 — the first attempt therefore produced an app with no icon at all. Each size/theme pair now lives in its own imageset (`MinNextIcon*16`, `MinNextIcon*128`, `MinNextIcon*1024`) and `--app-icon AppIcon` points at the light-only ten-slot set. The bundler fails on any `unassigned` warning, on a missing `Assets.car`/`AppIcon.icns`, and when `assetutil` finds fewer than four renditions (1x/2x × light/dark) for an icon image set, so a misdeclared catalog can no longer ship silently.
- Unbundled runs (`cargo run`) set the dock icon from the embedded 1024 px light/dark PNGs (`crates/app/src/icon.rs`, `NSImage` via `objc2`), so `objc2` is a non-optional macOS dependency of `crates/app`. `setApplicationIconImage:` pins one bitmap, so `icon.rs` registers `NSApplication` as an observer of `NSApplicationDidChangeEffectiveAppearanceNotification`; the `appearanceChanged:` method it installs on `GPUIApplication` re-applies the matching variant (the class must answer the selector, or AppKit's dispatch crashes the process). Bundled runs skip the pinned bitmap and leave `Assets.car` to macOS.
- Verified 2026-11-26 (macOS 27.3, Xcode 27.0, arm64): `./scripts/generate-icons.sh` round-trips through `iconutil`; the bundler compiles a clean catalog and, after `lsregister`, `NSWorkspace.icon(forFile:)` on `target/bundle/Min Next.app` returns the light artwork at 1024×1024 (previously the generic macOS application template); the bundle still launches (`browser engine initialized: CEF`). The unbundled path logs `app icon: light` and `instancesRespondToSelector: appearanceChanged:` is true, but a dark-appearance switch was not exercised (the system appearance could not be flipped in this session), and the icon in the Dock was not inspected by eye.

## GPUI dependency policy

The UI layer targets [GPUI Kit](https://github.com/longbridge/gpui-kit) (`gpui-kit`) as the single GPUI entry dependency; it bundles matching GPUI, GPUI Base, GPUI Component and default assets. Do not add a second GPUI distribution (`gpui-ce`, `gpui_ce_platform`, or a direct Zed revision) alongside it.

`crates/app/Cargo.toml` declares `gpui-kit = "0.11"`; `Cargo.lock` resolves it to `0.11.0` (with `gpui-base 0.11.0` and `gpui-component 0.11.0`). The app entry in `crates/app/src/main.rs` is:

```rust
gpui_kit::application().run(move |cx: &mut App| {
    gpui_kit::init(cx);
    open_window(window_options(cx), cx, |_window, cx| {
        cx.new(|_| BrowserShell { .. })
    })
    .expect("failed to open GPUI window");
    cx.activate(true);
});
```

Import GPUI types and `prelude` from `gpui_kit`, never from a second GPUI crate. Upstream's README on the default branch is not a version reference: on 2026-11-26 it still showed `gpui-kit = "0.7"` while `0.11.0` was resolvable. Treat `Cargo.lock` plus a successful build as the source of truth, and verify a version compiles and opens a window on macOS, Windows and Linux before relying on it; only macOS is verified.

## CEF backend (optional feature)

The workspace builds without CEF by default (mock engine). The CEF backend lives in `browser-engine` behind the `cef` feature and is macOS-only so far.

One-time setup: put the CEF binaries in a stable directory (see "CEF validation" below for the upstream flow):

```sh
cargo run -p export-cef-dir -- --force $HOME/.local/share/cef   # inside a cef-rs checkout
export CEF_PATH="$HOME/.local/share/cef"
```

Build, bundle and run:

```sh
./scripts/build-macos-app.sh --cef --run
# equivalent to:
# cargo build -p min-next-app --features cef
# python3 scripts/bundle-macos-app.py --binary target/debug/min-next-app
# ./target/bundle/Min Next.app/Contents/MacOS/min-next-app
```

`CEF_PATH` is needed at build time (`cef-dll-sys`); `bundle-macos-app.py` then copies the framework into `Contents/Frameworks` and creates one `<name> Helper*.app` per CEF child type — the bundle is ~434 MB. Copy, not symlink: the Chromium sandbox in helper processes cannot read a framework that resolves outside the bundle.

The bundle uses the display name throughout: `Min Next.app/Contents/MacOS/Min Next`, `CFBundleExecutable = Min Next`, and `Min Next Helper{, (GPU), (Renderer), (Plugin), (Alerts)}.app`. Renaming only the helpers is **not** safe — Chromium derives each helper's identity from the main executable's basename and the macOS sandbox then refuses the mismatch (`Sandbox setup failed`, then `GPU process isn't usable. Goodbye.` and a `Trace/BPT trap` crash). The cargo artifact keeps its own name (`min-next-app`); the bundler renames the copy, and nothing at runtime depends on the executable name — `current_exe` is only used to resolve the framework by relative path.

Runtime behaviour:

- Profile/cache: `~/Library/Application Support/Min-Next/cef`.
- CEF runs with `external_message_pump`; the app's 8 ms pump task calls `do_message_loop_work()` on the main thread. `run_message_loop()` is never used.
- Helper processes (`--type=...`) are detected at the very start of `main`, run `CefEngine::helper_process()` (sandbox init → load libcef → `execute_process`) and exit. They never create NSApp or start GPUI.
- Sandbox stays enabled; there is no `--no-sandbox` switch or `no_sandbox` setting.
- Startup order is fixed: load libcef (it registers the `Cr*` protocols) → patch `GPUIApplication` with the CEF protocols and `isHandlingSendEvent` methods → create NSApp through it → `cef::initialize`. Changing the order reintroduces the NSApp crash/panic recorded in `M0-CHECKLIST.md`.
- Focus: the CEF browser is a plain sibling view, so GPUI cannot reconcile first responder for it. `appkit::focus_host_view` makes GPUI's `NSView` first responder whenever a GPUI editor/overlay opens, and `CefBrowserHost::SetFocus(true)` hands it back to `RenderWidgetHostViewCocoa` when the page owns input. The shell keeps a root-tracked `content_focus` handle focused while the page is active so key bindings dispatch. `RUST_LOG=min_next_app=debug` logs the responder class after each switch.
- Compositing: CEF is added to the window content view as a sibling **below** GPUI's view, and browsers are sent to the back after creation. CEF builds request `WindowBackgroundAppearance::Transparent`, the root leaves the page area unpainted, and the window backing is white so the page shows through. `appkit::install_page_hit_test` replaces GPUIView's `hitTest:` (chaining GPUI's own native-view implementation, which already owns the selector) and returns `nil` over the page while `render` says no editor/overlay is open (`page_captures_input` → `set_page_capture`). Log proof after attach: content stack `[CefBrowserHostView, GPUIView]`; relaxed page `<nil>` / content `WebContentsViewCocoa`; captured page/chrome `GPUIView`. Pixels and overlay visuals are not verified (screen capture is unavailable).
- Consequence: while the find bar or downloads panel is open, the whole page area is captured by GPUI, so page links are not clickable until the overlay closes.
- Message pump: CEF runs with `external_message_pump`; `CefBrowserProcessHandler::on_schedule_message_pump_work` stores a deadline and `CefEngine::pump` enters `do_message_loop_work` when it is due. Release builds were observed to never receive that callback, so a 16 ms fallback pump keeps navigation and painting alive there; debug builds mostly follow the CEF schedule (~8 pumps/s idle).
- App Nap: `appkit::disable_app_nap()` keeps macOS from suspending the pump when the window is unfocused; without it a background window stopped receiving CEF events.
- Root surface: gpui-component's Root plugin paints the theme background across the window, which covered the CEF sibling. `appkit::make_page_transparent` clears the Root's background after the window is created (instance styles win over plugin styles); chrome, panels and the new-tab page paint their own.
- Live views: `ViewRuntime` keeps at most `MAX_LIVE_VIEWS` (10) browsers. Older inactive views are closed and reload their last URL when selected; the active tab is never evicted.

Known gaps: typing and IME inside the web view, resize/DPI visuals and mouse-wheel edge cases are unverified; every visited tab keeps a live CEF browser (hidden views are not throttled, so memory grows with open tabs); host Cmd/Ctrl shortcuts are forwarded from CEF through `BrowserEvent::HostShortcut`; that path is compile/unit-tested only because synthetic key injection is blocked in this environment. Esc and non-menu mouse/wheel gestures still go straight to the page.

## CEF validation

CEF is not a dependency of this workspace yet. Before embedding the browser surface into GPUI, validate the candidate Rust bindings and their `cefsimple` example as a separate smoke test.

Candidate project: <https://github.com/tauri-apps/cef-rs> (an upstream community project, not CEF's own distribution). It lists x86_64 and ARM64 on Linux, macOS and Windows as supported targets.

The steps below are transcribed from that README and were executed on macOS arm64 on 2026-11-26 against the `dev` branch at revision `7b6bf84` (`cef` 156.7.0, CEF 156.0.31 / Chromium 156.0.8078.100). Results are at the end of this section. Re-check the upstream README for the revision you use.

1. Clone `cef-rs` and decide where the CEF binaries live. By default the `cef-dll-sys` build script downloads them into its `OUT_DIR`, re-downloading for every new version. To share them instead:

   ```sh
   cargo run -p export-cef-dir -- --force $HOME/.local/share/cef
   export CEF_PATH="$HOME/.local/share/cef"
   export DYLD_FALLBACK_LIBRARY_PATH="$DYLD_FALLBACK_LIBRARY_PATH:$CEF_PATH:$CEF_PATH/Chromium Embedded Framework.framework/Libraries"
   ```

   The two `export` lines are the macOS variant; Linux uses `LD_LIBRARY_PATH`, Windows uses `$env:CEF_PATH` and `$env:PATH`. CEF binaries are large and platform-specific.

2. Bundle and launch the example:

   ```sh
   cargo run --bin bundle-cef-app -- cefsimple -o target/bundle
   open target/bundle/cefsimple.app
   ```

   On Linux run `./target/bundle/cefsimple.exe` instead; `--release` gives a much smaller bundle there. The macOS helper name and bundled resource directory are configured through `[package.metadata.cef.bundle]` in the example's `Cargo.toml`.

Do not commit downloaded CEF runtime binaries into this repository.

### Smoke test result (macOS arm64, 2026-11-26)

- `export-cef-dir` downloaded `cef_binary_156.0.31+ge603d97+chromium-156.0.8078.100_macosarm64_minimal` (SHA1-verified by the tool); 353 MB extracted to `~/.local/share/cef`.
- `bundle-cef-app` produced `target/bundle/cefsimple.app`, 332 MB.
- The browser process stays up and spawns six helpers: GPU, network service, storage service and three renderers. CEF multi-process startup works.
- `SIGTERM` to the browser process: all seven processes exit within one second, no leftovers.
- Not verified: whether the initial page (`https://www.google.com/`) actually painted (no visual inspection), and graceful quit through CEF's own message-loop shutdown or Cmd+Q. The termination above is forced, not graceful.
- CEF warns `Please customize CefSettings.root_cache_path for your application` and writes a default profile to `~/Library/Application Support/CEF`. The real adapter must set an app-owned cache path; the spike did not.

The checkout lived in `/tmp/cef-rs-smoke`; nothing was added to this workspace.

### Same-window embedding notes (macOS, 2026-11-26)

The adapter in `browser-engine` follows these findings, originally proven by a throwaway spike in `/tmp/gpui-cef-spike` (`gpui-kit` 0.11.0 + CEF 156.0.31) that loaded `https://example.com/` in a GPUI window:

- **NSApp ownership.** GPUI registers `GPUIApplication`, an `NSApplication` subclass with a `platform` ivar, and panics if NSApp is any other class. CEF wants NSApp to conform to `CrAppProtocol` / `CrAppControlProtocol`. The spike adds those protocols and `isHandlingSendEvent` / `setHandlingSendEvent:` to `GPUIApplication` at runtime, then creates NSApp through it before `cef::initialize`; CEF accepts the existing app object. In this run `objc_getProtocol("CefAppProtocol")` returned null, so only the `Cr*` protocols were added — re-check conformance when the CEF version changes.
- **Message loop.** Set `Settings { external_message_pump: 1, .. }` and call `do_message_loop_work()` on the main thread, for example from a GPUI foreground task every 8 ms. Do not call `run_message_loop()`: GPUI owns the NSApplication run loop.
- **Bundle layout.** macOS needs `<app>.app/Contents/{MacOS,Resources,Frameworks}`, the CEF framework under `Contents/Frameworks`, and one `<name> Helper*.app` per CEF child type. Helper processes must resolve the framework with `LibraryLoader::new(&current_exe, true)`; the browser process passes `false`. A bare binary fails with "icudtl.dat not found in bundle".
- **View handle.** Obtain `ns_view` from `window.window_handle()` (`raw_window_handle` 0.6, `AppKitWindowHandle`). GPUI's view is not flipped, so CEF rects use a bottom-left origin: a view at `y = 0, height = h - 40` sits below a 40 px toolbar row.
- **Sandbox.** The spike disabled the sandbox; the workspace adapter keeps it enabled and ships helper apps, which the sandbox requires. Do not add a `no_sandbox` escape hatch for release builds.

Open items from the spike: visual confirmation, input/focus/IME, resize, DPI, and shutdown through CEF's own message loop.

## Required integration experiments

1. Start GPUI and CEF independently on the same platform.
2. Decide whether native child-window embedding or CEF off-screen rendering (OSR) is the viable bridge. macOS: native child-view embedding is implemented and working.
3. Test keyboard focus, IME/input method, mouse wheel, pointer capture, resizing and high-DPI scaling.
4. Test renderer process crash and browser shutdown.
5. Repeat on macOS, Windows and Linux before claiming cross-platform M0 completion.

Record each result in [M0-CHECKLIST.md](M0-CHECKLIST.md); design rationale is in [TECHNICAL_DESIGN.md](TECHNICAL_DESIGN.md) §5.
