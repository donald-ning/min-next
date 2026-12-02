#[cfg(all(feature = "cef", target_os = "macos"))]
use browser_engine::CefEngine;
use browser_engine::TabId;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, Render, Subscription, actions, open_window};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use storage::Storage;
use suggestions::{BangCommand, CustomBang, PlaceView};
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

#[cfg(all(feature = "cef", target_os = "macos"))]
mod appkit;
#[cfg(all(feature = "cef", target_os = "macos"))]
mod appkit_page;
mod bookmark_io;
mod bookmarks;
mod chrome;
mod commands;
mod devscript;
mod downloads;
mod downloads_panel;
mod editor;
mod favicons;
mod find;
mod host_keys;
mod host_loop;
#[cfg(target_os = "macos")]
mod icon;
mod input_probe;
mod instant;
mod keymap_spec;
mod loop_profile;
mod menu;
mod min_rules;
mod navigation;
mod newtab;
mod open_panel;
mod page_capture;
mod palette;
mod password;
mod password_panel;
mod password_script;
mod place_view;
mod platform;
mod reader;
mod remote;
mod render;
mod save_panel;
mod search_engine;
mod search_panel;
mod search_suggest;
mod settings;
mod shell;
mod shell_actions;
mod shell_workspace;
mod sites;
mod suggestions;
mod tab_label;
mod tab_move;
mod tab_nav;
mod tabs;
mod task_sheet;
mod tasks;
mod theme;
mod types;
mod view_runtime;
use crate::menu::build_menus;
use crate::palette::PaletteCommand;
use crate::platform::{app_support_dir, make_engine, window_options};
#[cfg(all(feature = "cef", target_os = "macos"))]
use crate::platform::{cef_cache_dir, downloads_dir};
use crate::types::*;

actions!([
    NewTab,
    CloseTab,
    FocusLocation,
    StopOrDismiss,
    GoBack,
    GoForward,
    ReloadPage,
    NextTab,
    PrevTab,
    RestoreTab,
    SelectFirstTab,
    SelectLastTab,
    SelectTab1,
    SelectTab2,
    SelectTab3,
    SelectTab4,
    SelectTab5,
    SelectTab6,
    SelectTab7,
    SelectTab8,
    MoveTabLeft,
    MoveTabRight,
    NewTask,
    ToggleTasks,
    NextTask,
    PrevTask,
    ToggleBookmark,
    ShowBookmarks,
    ShowHistory,
    FindInPage,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    NewPrivateTab,
    OpenPalette,
    OpenSettings,
    ToggleFocusMode,
    ToggleFullscreen,
    ToggleReaderView,
    ToggleDownloads,
    PaletteUp,
    PaletteDown,
    QuitApp,
    CloseWindow,
    DuplicateTab,
    CloseAllTabs,
    CopyPageUrl,
    ShowMenu,
    ReloadIgnoringCache,
    CmdEnter,
    SelectTask1,
    SelectTask2,
    SelectTask3,
    SelectTask4,
    SelectTask5,
    SelectTask6,
    SelectTask7,
    SelectTask8,
    SelectTask9
]);
pub(crate) struct Shell {
    tasks: Vec<Task>,
    selected: usize,
    next_task_id: TaskId,
    next_tab_id: TabId,
    overlay: bool,
    /// Set when `BrowserEngine::initialize` failed; the page area explains it.
    engine_error: Option<String>,
    /// Wakes the host loop when UI state needs it to run (no polling).
    wake: futures::channel::mpsc::UnboundedSender<()>,
    calculator_copied: bool,
    menu_open: bool,
    palette_open: bool,
    settings_open: bool,
    record_history: bool,
    startup_tab_option: u8,
    search_engine: crate::search_engine::SearchEngine,
    /// Min `showDividerBetweenTabs`.
    show_tab_dividers: bool,
    /// Last 7.5 s tab-fade refresh.
    fade_tick: std::time::Instant,
    /// Tabs whose fade state was painted last; avoids repainting every tick.
    faded_tabs: Vec<TabId>,
    zoom_hint: Option<(f64, std::time::Instant)>,
    suggest_index: Option<usize>,
    last_download_completed: Option<std::time::Instant>,
    history_entries: i64,
    /// Most visited pages shown on the new-tab page.
    new_tab_sites: Vec<storage::HistoryEntry>,
    favicons: BTreeMap<String, std::sync::Arc<gpui_kit::Image>>,
    favicon_pending: BTreeSet<String>,
    /// Origin -> icon URL that failed once; a different URL may retry.
    favicon_failed: BTreeMap<String, String>,
    palette_query: String,
    palette_selected: usize,
    palette_scroll: gpui_kit::ScrollHandle,
    palette_pending: Option<PaletteCommand>,
    focus_mode: bool,
    focus_warning: bool,
    task_query: String,
    renaming: Option<usize>,
    mode: Mode,
    query: String,
    instant: Option<instant::InstantAnswer>,
    instant_query: String,
    instant_generation: u64,
    /// Tabs currently showing the injected reader view.
    reader_tabs: std::collections::BTreeSet<TabId>,
    /// Downloads seen from the engine and whether the panel is open.
    downloads: Vec<downloads::DownloadEntry>,
    downloads_open: bool,
    /// Inline `!bookmarks` tag editor and its add-tag field.
    bookmark_edit: Option<BookmarkEdit>,
    /// Distinct bookmark tags for editor suggestions; refreshed on open/edit
    /// instead of querying SQLite on every render.
    bookmark_tag_options: Vec<String>,
    /// Bookmarked URLs, refreshed only when the places revision changes. Keeps
    /// the tab strip and place rows off SQLite on every frame.
    bookmark_urls: BTreeSet<String>,
    /// Cached `!history`/`!bookmarks` rows and the revision they belong to.
    place_cache: Option<PlaceCache>,
    places_revision: u64,
    tag_input: Entity<InputState>,
    /// Tag being renamed from the `!bookmarks` tag bar.
    tag_rename: Option<String>,
    /// Transient status line (import/export, clear history, password removal).
    status_message: Option<(String, std::time::Instant)>,
    tag_rename_input: Entity<InputState>,
    pending_add_tag: bool,
    /// The bookmark editor closed; refocus the address field on the next tick.
    pending_focus_input: bool,
    /// Saved logins (metadata only; secrets live in the Keychain) and the panel.
    passwords: Vec<storage::PasswordEntry>,
    passwords_never_save: Vec<String>,
    passwords_open: bool,
    /// DuckDuckGo search completions for the current editor text.
    remote_suggestions: Vec<String>,
    remote_query: String,
    remote_generation: u64,
    hovered_tab: Option<usize>,
    /// Tabs fading out before removal (Min closes after a 150 ms animation).
    closing_tabs: Vec<ClosingTab>,
    hovered_place: Option<usize>,
    /// Focused row in a `!history` / `!bookmarks` list (headings included).
    place_selected: Option<usize>,
    /// Focused row in the `!` autocomplete or `!task` panel.
    panel_selected: Option<usize>,
    place_scroll: gpui_kit::ScrollHandle,
    /// Find-in-page bar (Min's `js/findinpage.js`).
    find_open: bool,
    find_query: String,
    find_matches: i32,
    find_active: i32,
    find_tab: Option<TabId>,
    /// Custom bangs (Min's `customBangs` setting) and their usage counts.
    custom_bangs: Vec<CustomBang>,
    bang_counts: BTreeMap<String, u32>,
    /// A bang phrase that needs the editor, filled on the next pump tick.
    pending_fill: Option<String>,
    /// A command bang that needs the window, run on the next pump tick.
    pending_bang: Option<BangCommand>,
    /// An argument-taking command bang (`!task …`) queued for the pump.
    pending_arg_bang: Option<(BangCommand, String)>,
    /// Settings' "add custom bang" pressed Enter; handled with a window.
    pending_add_bang: bool,
    last_wheel_close: Option<std::time::Instant>,
    storage: Option<Storage>,
    persisted_signature: Option<String>,
    /// Scratch buffer reused by the workspace signature, not a second copy.
    signature_buf: String,
    input: Entity<InputState>,
    task_search: Entity<InputState>,
    rename_input: Entity<InputState>,
    palette_input: Entity<InputState>,
    bang_input: Entity<InputState>,
    find_input: Entity<InputState>,
    /// Focus target that keeps key bindings live while the page has keyboard input.
    content_focus: gpui_kit::FocusHandle,
    commands: Rc<CommandQueue>,
    _input_subscription: Subscription,
    _task_subscription: Subscription,
    _rename_subscription: Subscription,
    _palette_subscription: Subscription,
    _bang_subscription: Subscription,
    _find_subscription: Subscription,
    _tag_subscription: Subscription,
    _tag_rename_subscription: Subscription,
    _appearance_subscription: Subscription,
}
fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    #[cfg(all(feature = "cef", target_os = "macos"))]
    if std::env::args().any(|arg| arg.starts_with("--type=")) {
        CefEngine::new(cef_cache_dir(), downloads_dir()).helper_process();
    }
    // Order: load libcef, patch GPUI's NSApplication class, create NSApp, init CEF.
    let (wake_tx, wake_rx) = futures::channel::mpsc::unbounded::<()>();
    let mut engine = make_engine();
    #[cfg(all(feature = "cef", target_os = "macos"))]
    {
        if !appkit::install() {
            warn!("NSApp protocol patch incomplete; CEF may reject synthetic events");
        }
        appkit::create_application_instance();
        appkit::disable_app_nap();
        appkit::install_shortcut_monitor(wake_tx.clone());
    }
    let engine_error = match engine.initialize() {
        Ok(()) => {
            info!("browser engine initialized: {ENGINE_NAME}");
            None
        }
        Err(error) => {
            tracing::error!("browser engine failed to start: {error}");
            Some(error.to_string())
        }
    };
    let storage = match Storage::open(&app_support_dir().join("history.db")) {
        Ok(storage) => Some(storage),
        Err(error) => {
            warn!("history storage unavailable: {error}");
            None
        }
    };
    let workspace = match storage.as_ref() {
        Some(storage) => match storage.load_workspace() {
            Ok(workspace) => workspace,
            Err(error) => {
                warn!("workspace restore failed: {error}");
                None
            }
        },
        None => None,
    };

    let engine = Rc::new(RefCell::new(engine));
    let commands: Rc<CommandQueue> = Rc::new(CommandQueue::new(wake_tx.clone()));

    let run_engine = engine.clone();
    let run_commands = commands.clone();
    // Unregistered SVG assets draw nothing, silently: no icon in release.
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            #[cfg(target_os = "macos")]
            crate::icon::install();
            cx.set_menus(build_menus(false));
            // Single source shared with the keymap audit tests.
            cx.bind_keys(keymap_spec::bindings());

            let commands = run_commands.clone();
            let (window, entity) = open_window(window_options(cx), cx, move |window, cx| {
                cx.new(|cx| {
                    Shell::new(
                        window,
                        cx,
                        commands.clone(),
                        wake_tx.clone(),
                        storage,
                        workspace,
                        engine_error,
                    )
                })
            })
            .expect("failed to open GPUI window");
            #[cfg(all(feature = "cef", target_os = "macos"))]
            let _ = window.update(cx, |_view, window, cx| {
                appkit::set_page_backdrop(window);
                appkit_page::install_page_hit_test(window);
                appkit::make_page_transparent(window, cx);
            });
            cx.activate(true);

            host_loop::spawn(
                cx,
                window,
                entity,
                run_engine.clone(),
                run_commands.clone(),
                wake_rx,
            );
        });

    engine.borrow_mut().shutdown();
    info!("browser engine shut down");
}
