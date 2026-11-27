use base64::Engine as _;
#[cfg(all(feature = "cef", target_os = "macos"))]
use browser_engine::CefEngine;
use browser_engine::{BrowserEvent, TabId};
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, Render, Subscription, actions, open_window};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;
use storage::Storage;
use suggestions::{BangCommand, CustomBang, PlaceView};
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

#[cfg(all(feature = "cef", target_os = "macos"))]
mod appkit;
mod bookmarks;
mod chrome;
mod devscript;
mod downloads;
mod editor;
mod favicons;
mod find;
mod host_keys;
#[cfg(target_os = "macos")]
mod icon;
mod input_probe;
mod instant;
mod keymap_spec;
mod menu;
mod min_rules;
mod navigation;
mod newtab;
mod palette;
mod password;
mod platform;
mod reader;
mod remote;
mod render;
mod save_panel;
mod search_engine;
mod search_panel;
mod settings;
mod shell;
mod suggestions;
mod tabs;
mod task_sheet;
mod tasks;
mod theme;
mod types;
mod view_runtime;
use crate::menu::build_menus;
use crate::palette::PaletteCommand;
use crate::platform::{app_support_dir, make_engine, view_placement, window_options};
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
    calculator_copied: bool,
    menu_open: bool,
    palette_open: bool,
    settings_open: bool,
    record_history: bool,
    startup_tab_option: u8,
    search_engine: crate::search_engine::SearchEngine,
    zoom_hint: Option<(f64, std::time::Instant)>,
    last_download_completed: Option<std::time::Instant>,
    history_entries: i64,
    /// Most visited pages shown on the new-tab page.
    new_tab_sites: Vec<storage::HistoryEntry>,
    /// Page icons by origin, plus in-flight and failed origins.
    favicons: BTreeMap<String, std::sync::Arc<gpui_kit::Image>>,
    favicon_pending: BTreeSet<String>,
    favicon_missing: BTreeSet<String>,
    palette_query: String,
    palette_selected: usize,
    palette_pending: Option<PaletteCommand>,
    focus_mode: bool,
    focus_warning: bool,
    task_query: String,
    renaming: Option<usize>,
    mode: Mode,
    query: String,
    /// DuckDuckGo instant answer for the current editor text.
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
    tag_input: Entity<InputState>,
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
    hovered_place: Option<usize>,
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
    input: Entity<InputState>,
    task_search: Entity<InputState>,
    rename_input: Entity<InputState>,
    palette_input: Entity<InputState>,
    bang_input: Entity<InputState>,
    find_input: Entity<InputState>,
    /// Focus target that keeps key bindings live while the page has keyboard input.
    content_focus: gpui_kit::FocusHandle,
    commands: Rc<RefCell<Vec<Command>>>,
    _input_subscription: Subscription,
    _task_subscription: Subscription,
    _rename_subscription: Subscription,
    _palette_subscription: Subscription,
    _bang_subscription: Subscription,
    _find_subscription: Subscription,
    _tag_subscription: Subscription,
    _appearance_subscription: Subscription,
}
fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    // CEF child processes must run nothing but the CEF subprocess entry point:
    // no NSApp, no GPUI. Handle them before any other startup work.
    #[cfg(all(feature = "cef", target_os = "macos"))]
    if std::env::args().any(|arg| arg.starts_with("--type=")) {
        CefEngine::new(cef_cache_dir(), downloads_dir()).helper_process();
    }
    // Order matters: load libcef (it registers the Cr* protocols), patch GPUI's
    // NSApplication class with the CEF protocols, create NSApp through GPUI's
    // class, and only then let CEF initialize.
    let mut engine = make_engine();
    #[cfg(all(feature = "cef", target_os = "macos"))]
    {
        if !appkit::install() {
            warn!("NSApp protocol patch incomplete; CEF may reject synthetic events");
        }
        appkit::create_application_instance();
        appkit::disable_app_nap();
        appkit::install_shortcut_monitor();
    }
    if let Err(error) = engine.initialize() {
        eprintln!("failed to initialize browser engine: {error}");
    }
    info!("browser engine initialized: {ENGINE_NAME}");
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
    let commands: Rc<RefCell<Vec<Command>>> = Rc::new(RefCell::new(Vec::new()));

    let run_engine = engine.clone();
    let run_commands = commands.clone();
    // Without the asset source every SVG icon (task trash, folder, …) renders
    // as blank space; GPUI silently draws nothing for unresolvable SVG paths.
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
            cx.new(|cx| Shell::new(window, cx, commands.clone(), storage, workspace))
        })
        .expect("failed to open GPUI window");
        #[cfg(all(feature = "cef", target_os = "macos"))]
        let _ = window.update(cx, |_view, window, cx| {
            appkit::set_page_backdrop(window);
            appkit::install_page_hit_test(window);
            appkit::make_page_transparent(window, cx);
        });
        cx.activate(true);

        let task_engine = run_engine.clone();
        let task_commands = run_commands.clone();
        cx.spawn(async move |cx| {
            let mut views = view_runtime::ViewRuntime::default();

            let mut tick: u32 = 0;
            let mut last_scale: Option<f32> = None;
            let mut script = devscript::Script::from_env();
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(8))
                    .await;
                tick = tick.wrapping_add(1);
                if tick % 60 == 0 {
                    entity.update(cx, |shell, _cx| shell.persist_if_changed());
                }
                let pending = entity.update(cx, |shell, _cx| shell.palette_pending.take());
                if let Some(command) = pending {
                    let _ = window.update(cx, |_view, window, cx| {
                        entity.update(cx, |shell, cx| shell.run_palette(command, window, cx));
                    });
                }
                let pending_bang = entity.update(cx, |shell, _cx| shell.pending_bang.take());
                if let Some(command) = pending_bang {
                    let _ = window.update(cx, |_view, window, cx| {
                        entity.update(cx, |shell, cx| shell.run_bang_command(command, window, cx));
                    });
                }
                let pending_arg =
                    entity.update(cx, |shell, _cx| shell.pending_arg_bang.take());
                if let Some((command, arg)) = pending_arg {
                    let _ = window.update(cx, |_view, window, cx| {
                        entity.update(cx, |shell, cx| {
                            shell.run_arg_bang(command, &arg, window, cx)
                        });
                    });
                }
                let pending_fill = entity.update(cx, |shell, _cx| shell.pending_fill.take());
                if let Some(text) = pending_fill {
                    let _ = window.update(cx, |_view, window, cx| {
                        entity.update(cx, |shell, cx| shell.apply_fill(&text, window, cx));
                    });
                }
                let add_bang =
                    entity.update(cx, |shell, _cx| std::mem::take(&mut shell.pending_add_bang));
                if add_bang {
                    let _ = window.update(cx, |_view, window, cx| {
                        entity.update(cx, |shell, cx| shell.add_custom_bang(window, cx));
                    });
                }
                let add_tag =
                    entity.update(cx, |shell, _cx| std::mem::take(&mut shell.pending_add_tag));
                if add_tag {
                    let _ = window.update(cx, |_view, window, cx| {
                        entity.update(cx, |shell, cx| shell.add_tag_from_input(window, cx));
                    });
                }
                let refocus = entity.update(cx, |shell, _cx| {
                    std::mem::take(&mut shell.pending_focus_input)
                });
                if refocus {
                    let _ = window.update(cx, |_view, window, cx| {
                        entity.update(cx, |shell, cx| {
                            shell.input.update(cx, |state, cx| state.focus(window, cx));
                            cx.notify();
                        });
                    });
                }
                if let Some(step) = script.as_mut().and_then(|script| script.poll(tick)) {
                    match step {
                        devscript::Step::Keys(keys) => {
                            info!("[script] keys {keys:?}");
                            let _ = window.update(cx, |_view, window, cx| {
                                let os = cx.platform_info().os;
                                for key in keys {
                                    match gpui_kit::Keystroke::parse_with_os(&key, os) {
                                        Ok(keystroke) => {
                                            let dispatched = window.dispatch_keystroke(keystroke, cx);
                                            info!(
                                                "[script] dispatched {key:?}: {dispatched} (focus {})",
                                                window.focused(cx).is_some()
                                            );
                                        }
                                        Err(error) => {
                                            info!("[script] bad keystroke {key:?}: {error}")
                                        }
                                    }
                                }
                            });
                        }
                        devscript::Step::Type(text) => {
                            let _ = window.update(cx, |_view, window, cx| {
                                let os = cx.platform_info().os;
                                for ch in text.chars() {
                                    // A literal space is not a parseable key name.
                                    let token = if ch == ' ' {
                                        "space".to_string()
                                    } else {
                                        ch.to_string()
                                    };
                                    if let Ok(keystroke) =
                                        gpui_kit::Keystroke::parse_with_os(&token, os)
                                    {
                                        window.dispatch_keystroke(keystroke, cx);
                                    }
                                }
                            });
                            let (value, mode) = entity.update(cx, |shell, cx| {
                                (shell.input.read(cx).value().to_string(), shell.mode)
                            });
                            info!(
                                "[script] typed {text:?}; address value {value:?}; mode {mode:?}"
                            );
                        }
                        devscript::Step::FocusLocation => {
                            info!("[script] focus-location");
                            let _ = window.update(cx, |_view, window, cx| {
                                entity.update(cx, |shell, cx| shell.focus_location(window, cx));
                            });
                        }
                        devscript::Step::Eval(payload) => {
                            match base64::engine::general_purpose::STANDARD.decode(&payload) {
                                Ok(bytes) => match String::from_utf8(bytes) {
                                    Ok(code) => {
                                        info!("[script] eval {} bytes", code.len());
                                        if let Some(tab) = views.active() {
                                            let _ = task_engine.borrow_mut().execute_script(tab, &code);
                                        }
                                    }
                                    Err(_) => info!("[script] eval payload is not UTF-8"),
                                },
                                Err(error) => info!("[script] bad eval payload: {error}"),
                            }
                        }
                        devscript::Step::Sleep(ms) => info!("[script] sleep {ms} ms"),
                        step @ (devscript::Step::Resize(..)
                        | devscript::Step::Post(..)) => {
                            let _ = window.update(cx, |_view, window, _| {
                                devscript::run_window_step(step, window);
                            });
                        }
                        devscript::Step::Quit => {
                            info!("[script] quit");
                            let _ = window.update(cx, |_view, _window, cx| cx.quit());
                        }
                    }
                }
                task_engine.borrow_mut().pump();
                let _ = entity.update(cx, |shell, cx| {
                    shell.expire_zoom_hint(cx);
                    shell.expire_download_panel(cx);
                });

                #[cfg(all(feature = "cef", target_os = "macos"))]
                for token in appkit::take_host_shortcuts() {
                    let _ = window.update(cx, |_view, w, c| host_keys::dispatch(w, c, &token));
                }
                let queued: Vec<Command> = {
                    let mut queue = task_commands.borrow_mut();
                    std::mem::take(&mut *queue)
                };
                for command in queued {
                    match command {
                        Command::Activate { tab } => {
                            views.activate(&mut **task_engine.borrow_mut(), tab);
                        }
                        Command::Navigate { tab, url } => {
                            views.navigate(&mut **task_engine.borrow_mut(), tab, &url);
                        }
                        Command::Back { tab } => {
                            let _ = task_engine.borrow_mut().go_back(tab);
                        }
                        Command::Forward { tab } => {
                            let _ = task_engine.borrow_mut().go_forward(tab);
                        }
                        Command::Stop { tab } => {
                            let _ = task_engine.borrow_mut().stop(tab);
                        }
                        Command::Reload { tab } => {
                            let _ = task_engine.borrow_mut().reload(tab);
                        }
                        Command::ReloadIgnoringCache { tab } => {
                            let _ = task_engine.borrow_mut().reload_ignore_cache(tab);
                        }
                        Command::Find {
                            tab,
                            query,
                            forward,
                            find_next,
                        } => {
                            if let Err(error) = task_engine
                                .borrow_mut()
                                .find(tab, &query, forward, find_next)
                            {
                                tracing::debug!("find: {error}");
                            }
                        }
                        Command::StopFind {
                            tab,
                            keep_selection,
                        } => {
                            let _ = task_engine.borrow_mut().stop_finding(tab, keep_selection);
                        }
                        Command::Zoom { tab, level } => {
                            if let Err(error) = task_engine.borrow_mut().set_zoom_level(tab, level)
                            {
                                tracing::debug!("zoom: {error}");
                            }
                        }
                        Command::ExecuteScript { tab, code } => {
                            if let Err(error) = task_engine.borrow_mut().execute_script(tab, &code) {
                                tracing::debug!("script: {error}");
                            }
                        }
                        Command::SetPageFocus { tab, focused } => {
                            if focused {
                                // GPUI focus first (key bindings), then hand the
                                // AppKit first responder to CEF so typing and the
                                // input method reach the page.
                                let _ = window.update(cx, |_view, window, cx| {
                                    entity.update(cx, |shell, cx| shell.focus_content(window, cx));
                                });
                                let _ = task_engine.borrow_mut().set_focus(tab, true);
                            } else {
                                let _ = task_engine.borrow_mut().set_focus(tab, false);
                                #[cfg(all(feature = "cef", target_os = "macos"))]
                                let _ = window.update(cx, |_view, window, _cx| {
                                    appkit::focus_host_view(window)
                                });
                            }
                            #[cfg(all(feature = "cef", target_os = "macos"))]
                            tracing::debug!(
                                "focus: {} → first responder {}",
                                if focused { "page" } else { "host UI" },
                                appkit::first_responder_name()
                            );
                        }
                        Command::Close { tab } => {
                            views.close(&mut **task_engine.borrow_mut(), tab);
                        }
                        Command::ControlDownload { file, action } => {
                            let result = match action {
                                DownloadAction::Pause => {
                                    task_engine.borrow_mut().pause_download(&file)
                                }
                                DownloadAction::Resume => {
                                    task_engine.borrow_mut().resume_download(&file)
                                }
                                DownloadAction::Cancel => {
                                    task_engine.borrow_mut().cancel_download(&file)
                                }
                            };
                            if let Err(error) = result {
                                tracing::debug!("download control: {error}");
                            }
                        }
                    }
                }
                if views.needs_attach() && task_engine.borrow().is_ready() {
                    let placement = window
                        .update(cx, |_view, window, _| view_placement(window))
                        .ok()
                        .flatten();
                    if let Some((parent, bounds)) = placement
                        && let Some(tab) = views.active()
                        && let Some((url, private)) =
                            entity.update(cx, |shell, _cx| shell.tab_url_and_private(tab))
                    {
                        let factor = entity.update(cx, |shell, _cx| shell.tab_zoom_factor(tab));
                        let editor_open =
                            entity.update(cx, |shell, _cx| shell.mode == Mode::Search);
                        let created = views.ensure(
                            &mut **task_engine.borrow_mut(),
                            parent,
                            bounds,
                            private,
                            zoom_level(factor),
                            editor_open,
                            &url,
                        );
                        if created {
                            if editor_open {
                                #[cfg(all(feature = "cef", target_os = "macos"))]
                                let _ = window.update(cx, |_view, window, _cx| {
                                    appkit::focus_host_view(window)
                                });
                            } else {
                                let _ = window.update(cx, |_view, window, cx| {
                                    entity.update(cx, |shell, cx| {
                                        shell.focus_content(window, cx)
                                    });
                                });
                                // focus_content gives AppKit first responder to
                                // GPUIView; the page must own it for typing.
                                let _ = task_engine.borrow_mut().set_focus(tab, true);
                            }
                            #[cfg(all(feature = "cef", target_os = "macos"))]
                            tracing::debug!(
                                "focus: attach (editor {editor_open}) → first responder {}",
                                appkit::first_responder_name()
                            );
                            #[cfg(all(feature = "cef", target_os = "macos"))]
                            if cfg!(debug_assertions)
                                || std::env::var_os("MIN_NEXT_LOG_STACK").is_some()
                            {
                                let _ = window.update(cx, |_view, window, _cx| {
                                    appkit::log_page_stack(window)
                                });
                            }
                        }
                    }
                }
                // Background tabs (a link opened with the background
                // disposition) queue their URL but get no view from `ensure`,
                // which only handles the active tab.
                if task_engine.borrow().is_ready()
                    && !views.queued_tabs().is_empty()
                    && let Ok(Some((parent, bounds))) =
                        window.update(cx, |_view, window, _| view_placement(window))
                {
                    for tab in views.queued_tabs() {
                        let Some((private, factor)) = entity
                            .update(cx, |shell, _cx| shell.background_tab_info(tab))
                        else {
                            continue;
                        };
                        views.prepare_hidden(
                            &mut **task_engine.borrow_mut(),
                            parent,
                            bounds,
                            private,
                            factor,
                            tab,
                        );
                    }
                }

                if tick % 2 == 0
                    && let Ok((Some((_, bounds)), scale)) = window.update(cx, |_view, window, _| {
                        (view_placement(window), window.scale_factor())
                    })
                {
                    if last_scale.is_none_or(|previous| (previous - scale).abs() > 0.001) {
                        if last_scale.is_some() {
                            tracing::info!("window: scale factor {scale}");
                            // Same bounds can now mean a different pixel size.
                            views.invalidate_bounds();
                        }
                        last_scale = Some(scale);
                    }
                    views.resize_if_changed(&mut **task_engine.borrow_mut(), bounds);
                }

                let events = task_engine.borrow_mut().take_events();
                if !events.is_empty() {
                    for event in &events {
                        tracing::debug!("browser event: {event:?}");
                        match event {
                            BrowserEvent::HostShortcut { keystroke } => {
                                let token = keystroke.clone();
                                let _ = window.update(cx, |_view, window, cx| {
                                    host_keys::dispatch(window, cx, &token);
                                });
                            }
                            BrowserEvent::FaviconUrls { tab_id, urls } => {
                                if let Some(tab) = tab_id {
                                    let urls = urls.clone();
                                    entity.update(cx, |shell, cx| {
                                        shell.request_favicon(*tab, urls, cx)
                                    });
                                }
                            }
                            BrowserEvent::CustomUrl {
                                tab_id,
                                frame_url,
                                url,
                            } => {
                                if let Some(query) = password::decode_query(url) {
                                    match query.action.as_str() {
                                        "request" => {
                                            let script = entity.update(cx, |shell, _cx| {
                                                shell.autofill_script(frame_url)
                                            });
                                            if let (Some(script), Some(tab)) = (script, tab_id) {
                                                let _ = task_engine
                                                    .borrow_mut()
                                                    .execute_script(*tab, &script);
                                            }
                                        }
                                        "capture" => {
                                            entity.update(cx, |shell, _cx| {
                                                shell.capture_password(frame_url, &query)
                                            });
                                        }
                                        "ignore" => {
                                            entity.update(cx, |shell, _cx| {
                                                shell.ignore_password_site(frame_url)
                                            });
                                        }
                                        _ => {}
                                    }
                                }
                            }
                            BrowserEvent::WindowOpen {
                                tab_id,
                                url,
                                disposition,
                                ..
                            } => {
                                let (source, url, disposition) =
                                    (*tab_id, url.clone(), *disposition);
                                let _ = window.update(cx, |_view, window, cx| {
                                    entity.update(cx, |shell, cx| {
                                        shell.open_link_in_tab(
                                            source,
                                            &url,
                                            disposition,
                                            window,
                                            cx,
                                        )
                                    });
                                });
                            }
                            BrowserEvent::LoadFinished { tab_id } => {
                                if let Some((url, private)) = entity.update(cx, |shell, _cx| {
                                    shell.tab_url_and_private(*tab_id)
                                }) && !private
                                    && (url.starts_with("http://") || url.starts_with("https://"))
                                {
                                    let _ = task_engine
                                        .borrow_mut()
                                        .execute_script(*tab_id, password::SCRIPT);
                                }
                                if std::env::var_os("MIN_NEXT_LOG_INPUT").is_some() {
                                    let _ = task_engine
                                        .borrow_mut()
                                        .execute_script(*tab_id, input_probe::SCRIPT);
                                }
                            }
                            _ => {}
                        }
                    }
                    let _ = entity.update(cx, |shell, cx| {
                        for event in events {
                            shell.apply(event);
                        }
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    });

    engine.borrow_mut().shutdown();
    info!("browser engine shut down");
}
