#[cfg(all(feature = "cef", target_os = "macos"))]
use browser_engine::CefEngine;
#[cfg(not(all(feature = "cef", target_os = "macos")))]
use browser_engine::MockBrowserEngine;
use browser_engine::{BrowserEngine, BrowserError, BrowserEvent, ParentView, TabId, ViewRect};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Icon, Sizable, Size};
#[cfg(target_os = "macos")]
use gpui_kit::point;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Div, Entity, FontWeight, KeyBinding, Menu, MenuItem,
    MouseButton, Render, ScrollEvent, Stateful, Subscription, TitlebarOptions, Window,
    WindowBounds, WindowControlArea, WindowOptions, actions, div, open_window, px, rgb, rgba, size,
};
use gpui_kit::{ClipboardItem, SharedString};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;
use storage::{ClosedTab, Storage, Workspace, WorkspaceTab, WorkspaceTask};
use suggestions::{
    BangCommand, BangMatch, BangMatchAction, BangPlugin, BangResolution, BookmarkPlugin,
    CalculatorPlugin, CustomBang, CustomBangPlugin, HistoryPlugin, OpenTabsPlugin, PlaceView,
    SearchPlugin, Suggestion, SuggestionKind, SuggestionPlugin, bang_autocomplete, collect,
    normalize_location, parse_place_view, place_rows, resolve_bang,
};
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

#[cfg(all(feature = "cef", target_os = "macos"))]
mod appkit;
mod suggestions;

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
    NewPrivateTab,
    OpenPalette,
    OpenSettings,
    ToggleFocusMode,
    QuitApp
]);

/// Native macOS menu bar (dispatched through the same actions as key bindings).
fn build_menus(focus_mode: bool) -> Vec<Menu> {
    vec![
        Menu::new("Min-Next").items([
            MenuItem::action("Settings…", OpenSettings),
            MenuItem::separator(),
            MenuItem::action("Quit Min-Next", QuitApp),
        ]),
        Menu::new("File").items([
            MenuItem::action("New Tab", NewTab),
            MenuItem::action("New Private Tab", NewPrivateTab),
            MenuItem::action("New Task", NewTask),
            MenuItem::separator(),
            MenuItem::action("Bookmark This Page", ToggleBookmark),
            MenuItem::action("Bookmarks", ShowBookmarks),
            MenuItem::action("History", ShowHistory),
            MenuItem::action("Reload", ReloadPage),
            MenuItem::action("Close Tab", CloseTab),
            MenuItem::separator(),
            MenuItem::action("Command Palette", OpenPalette),
            MenuItem::action("Settings…", OpenSettings),
        ]),
        Menu::new("Edit").items([MenuItem::action("Find", FindInPage)]),
        Menu::new("View").items([
            MenuItem::action("Task Sheet", ToggleTasks),
            MenuItem::action("Focus Mode", ToggleFocusMode).checked(focus_mode),
        ]),
    ]
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PaletteCommand {
    NewTab,
    NewPrivateTab,
    NewTask,
    Bookmark,
    ShowBookmarks,
    ShowHistory,
    Find,
    Reload,
    CloseTab,
    ToggleFocus,
    TaskSheet,
    NextTask,
    PrevTask,
    NextTab,
    PrevTab,
    Quit,
}

const PALETTE: &[(PaletteCommand, &str, &str)] = &[
    (PaletteCommand::NewTab, "New Tab", "⌘T"),
    (PaletteCommand::NewPrivateTab, "New Private Tab", "⇧⌘P"),
    (PaletteCommand::NewTask, "New Task", "⌘N"),
    (PaletteCommand::CloseTab, "Close Tab", "⌘W"),
    (PaletteCommand::Bookmark, "Bookmark This Page", "⌘D"),
    (PaletteCommand::ShowBookmarks, "Show Bookmarks", "⇧⌘B"),
    (PaletteCommand::ShowHistory, "Show History", "⇧⌘H"),
    (PaletteCommand::Find, "Find in Page", "⌘F"),
    (PaletteCommand::Reload, "Reload", "⌘R"),
    (PaletteCommand::TaskSheet, "Open Task Sheet", "⇧⌘E"),
    (PaletteCommand::ToggleFocus, "Toggle Focus Mode", ""),
    (PaletteCommand::NextTask, "Next Task", "⌘]"),
    (PaletteCommand::PrevTask, "Previous Task", "⌘["),
    (PaletteCommand::NextTab, "Next Tab", "⌃⇥"),
    (PaletteCommand::PrevTab, "Previous Tab", "⌃⇧⇥"),
    (PaletteCommand::Quit, "Quit Min-Next", "⌘Q"),
];

fn palette_matches(query: &str) -> Vec<(PaletteCommand, &'static str, &'static str)> {
    let needle = query.trim().to_lowercase();
    PALETTE
        .iter()
        .copied()
        .filter(|(_, label, _)| needle.is_empty() || label.to_lowercase().contains(&needle))
        .collect()
}

/// Min's navbar is 36 px tall on macOS (36 + control-space-top elsewhere).
const TITLEBAR_HEIGHT: f32 = 36.;
/// Web content starts right below the single title bar row.
const CHROME_HEIGHT: f32 = TITLEBAR_HEIGHT;

#[cfg(target_os = "macos")]
const TITLEBAR_LEFT_INSET: f32 = 75.;
#[cfg(not(target_os = "macos"))]
const TITLEBAR_LEFT_INSET: f32 = 5.;

const HOME_URL: &str = "https://example.com/";

/// Entries listed by the `!history` / `!bookmarks` views. Min lazily renders up
/// to 1000; this panel has no scrolling yet, so it shows the newest few.
const PLACE_VIEW_LIMIT: usize = 10;

const ENGINE_NAME: &str = if cfg!(all(feature = "cef", target_os = "macos")) {
    "CEF"
} else {
    "mock"
};

// Min's light theme: white navbar/web area, black text, subtle black overlays.
// Active tab = rgba(0,0,0,0.06) over white; hover = 0.03; separator = 0.075.
const PAGE_BG: u32 = 0xffffff;
const CHROME_BG: u32 = 0xffffff;
const TAB_ACTIVE_BG: u32 = 0xf0f0f0;
const TAB_HOVER_BG: u32 = 0xf8f8f8;
const HOVER_BG: u32 = 0xf0f0f0;
const BORDER: u32 = 0xececec;
const TEXT: u32 = 0x000000;
const TEXT_DIM: u32 = 0x6f6f74;

fn window_options(cx: &mut App) -> WindowOptions {
    WindowOptions {
        titlebar: Some(titlebar_options()),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1120.), px(760.)),
            cx,
        ))),
        window_min_size: Some(size(px(560.), px(360.))),
        ..Default::default()
    }
}

#[cfg(target_os = "macos")]
fn titlebar_options() -> TitlebarOptions {
    TitlebarOptions {
        title: Some("Min-Next".into()),
        appears_transparent: true,
        // 36 px row: (36 - 14) / 2 = 11 keeps the buttons centered.
        traffic_light_position: Some(point(px(14.), px(11.))),
    }
}

#[cfg(not(target_os = "macos"))]
fn titlebar_options() -> TitlebarOptions {
    TitlebarOptions {
        title: Some("Min-Next".into()),
        appears_transparent: false,
        traffic_light_position: None,
    }
}

fn make_engine() -> Box<dyn BrowserEngine> {
    #[cfg(all(feature = "cef", target_os = "macos"))]
    {
        let mut engine = CefEngine::new(cef_cache_dir());
        // libcef registers the Cr* app protocols while loading, so the framework
        // must be loaded before NSApp is patched.
        if let Err(error) = engine.load_framework() {
            eprintln!("failed to load the CEF framework: {error}");
        }
        Box::new(engine)
    }
    #[cfg(not(all(feature = "cef", target_os = "macos")))]
    {
        Box::new(MockBrowserEngine::default())
    }
}

fn app_support_dir() -> std::path::PathBuf {
    match std::env::var_os("HOME") {
        Some(home) => std::path::PathBuf::from(home).join("Library/Application Support/Min-Next"),
        None => std::env::temp_dir().join("min-next"),
    }
}

#[cfg(all(feature = "cef", target_os = "macos"))]
fn cef_cache_dir() -> std::path::PathBuf {
    app_support_dir().join("cef")
}

fn view_placement(window: &mut Window) -> Option<(ParentView, ViewRect)> {
    #[cfg(all(feature = "cef", target_os = "macos"))]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};

        let handle = window.window_handle().ok()?;
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
            return None;
        };
        let ns_view = appkit.ns_view.as_ptr();
        let viewport = window.viewport_size();
        let width: f32 = viewport.width.into();
        let height: f32 = viewport.height.into();
        // GPUI's view is not flipped: y = 0 is the bottom edge.
        let flipped: bool = unsafe {
            let view = ns_view.cast::<objc2::runtime::AnyObject>();
            objc2::msg_send![view, isFlipped]
        };
        let content_height = (height - CHROME_HEIGHT).max(1.0);
        let bounds = ViewRect {
            x: 0,
            y: if flipped { CHROME_HEIGHT as i32 } else { 0 },
            width: width.max(1.0) as i32,
            height: content_height as i32,
        };
        Some((unsafe { ParentView::from_ns_view(ns_view) }, bounds))
    }
    #[cfg(not(all(feature = "cef", target_os = "macos")))]
    {
        let _ = window;
        Some((ParentView::NONE, ViewRect::default()))
    }
}

/// UI -> engine commands. Tabs live in the UI; the engine only hosts the active tab.
enum Command {
    Activate {
        tab: TabId,
    },
    Navigate {
        tab: TabId,
        url: String,
    },
    Back {
        tab: TabId,
    },
    Forward {
        tab: TabId,
    },
    Reload {
        tab: TabId,
    },
    Stop {
        tab: TabId,
    },
    Find {
        tab: TabId,
        query: String,
        forward: bool,
        find_next: bool,
    },
    StopFind {
        tab: TabId,
        keep_selection: bool,
    },
    Close {
        tab: TabId,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Min's default: tabs fill the title bar.
    Tabs,
    /// The address bar replaces the tab strip.
    Search,
}

#[derive(Clone)]
struct DraggedTab {
    task: TaskId,
    from: usize,
    title: String,
}

struct DragGhost {
    title: String,
}

impl Render for DragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.))
            .py(px(4.))
            .rounded(px(6.))
            .bg(rgb(TAB_ACTIVE_BG))
            .border_1()
            .border_color(rgb(BORDER))
            .text_size(px(12.))
            .text_color(rgb(TEXT))
            .child(self.title.clone())
    }
}

struct TabInfo {
    id: TabId,
    title: String,
    url: String,
    is_loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
    private: bool,
}

impl TabInfo {
    fn new(id: TabId, url: &str) -> Self {
        Self {
            id,
            title: if url.is_empty() {
                "New Tab".into()
            } else {
                url.into()
            },
            url: url.into(),
            is_loading: false,
            can_go_back: false,
            can_go_forward: false,
            private: false,
        }
    }
}

type TaskId = u64;

/// Min's Task: a named group of tabs with its own selection (`js/tabState/task.js`).
struct Task {
    id: TaskId,
    name: String,
    tabs: Vec<TabInfo>,
    active: usize,
    collapsed: bool,
    created_at: i64,
    /// Per-task restore stack (Min keeps this on the task).
    closed: Vec<(String, String)>,
}

impl Task {
    fn new(id: TaskId, name: String, tab: TabInfo) -> Self {
        Self {
            id,
            name,
            tabs: vec![tab],
            active: 0,
            collapsed: false,
            created_at: now_epoch(),
            closed: Vec::new(),
        }
    }
}

fn now_epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default()
}

/// Formats a Unix timestamp as `YYYY-MM-DD` (civil-from-days, no dependencies).
fn format_epoch(epoch: i64) -> String {
    if epoch <= 0 {
        return String::new();
    }
    let days = epoch.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

struct Shell {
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
    history_entries: i64,
    palette_query: String,
    palette_pending: Option<PaletteCommand>,
    focus_mode: bool,
    focus_warning: bool,
    task_query: String,
    renaming: Option<usize>,
    mode: Mode,
    query: String,
    hovered_tab: Option<usize>,
    hovered_place: Option<usize>,
    /// Find-in-page bar (Min's `js/findinpage.js`).
    find_open: bool,
    find_query: String,
    find_matches: i32,
    find_active: i32,
    find_tab: Option<TabId>,
    /// Tracks the find field's focus so the pump can hand it back to the page.
    find_focused: bool,
    /// Custom bangs (Min's `customBangs` setting) and their usage counts.
    custom_bangs: Vec<CustomBang>,
    bang_counts: BTreeMap<String, u32>,
    /// A bang phrase that needs the editor, filled on the next pump tick.
    pending_fill: Option<String>,
    /// A command bang that needs the window, run on the next pump tick.
    pending_bang: Option<BangCommand>,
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
    commands: Rc<RefCell<Vec<Command>>>,
    _input_subscription: Subscription,
    _task_subscription: Subscription,
    _rename_subscription: Subscription,
    _palette_subscription: Subscription,
    _bang_subscription: Subscription,
    _find_subscription: Subscription,
}

impl Shell {
    fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        commands: Rc<RefCell<Vec<Command>>>,
        storage: Option<Storage>,
        workspace: Option<Workspace>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search or enter address"));
        let subscription = cx.subscribe(&input, |shell, _, event: &InputEvent, cx| match event {
            InputEvent::PressEnter { .. } => {
                let text = shell.input.read(cx).value().to_string();
                shell.press_enter(&text, cx);
            }
            InputEvent::Change => {
                shell.query = shell.input.read(cx).value().to_string();
                shell.calculator_copied = false;
                shell.hovered_place = None;
                cx.notify();
            }
            _ => {}
        });
        input.update(cx, |state, cx| state.focus(window, cx));

        let task_search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search tasks and tabs"));
        let task_subscription = cx.subscribe(&task_search, |shell, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                shell.task_query = shell.task_search.read(cx).value().to_string();
                cx.notify();
            }
        });
        let palette_input = cx.new(|cx| InputState::new(window, cx).placeholder("Type a command"));
        let palette_subscription = cx.subscribe(
            &palette_input,
            |shell, _, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    shell.palette_query = shell.palette_input.read(cx).value().to_string();
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    let matches = palette_matches(&shell.palette_query);
                    shell.palette_pending = matches.first().map(|(command, _, _)| *command);
                    cx.notify();
                }
                _ => {}
            },
        );
        let rename_input = cx.new(|cx| InputState::new(window, cx));
        let rename_subscription =
            cx.subscribe(&rename_input, |shell, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    shell.commit_rename(cx);
                }
            });

        let bang_input = cx
            .new(|cx| InputState::new(window, cx).placeholder("!phrase https://example.com/?q=%s"));
        let bang_subscription = cx.subscribe(&bang_input, |shell, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                shell.pending_add_bang = true;
                cx.notify();
            }
        });

        let find_input = cx.new(|cx| InputState::new(window, cx).placeholder("Search in Page"));
        let find_subscription =
            cx.subscribe(
                &find_input,
                |shell, _, event: &InputEvent, cx| match event {
                    InputEvent::Change => {
                        shell.find_query = shell.find_input.read(cx).value().to_string();
                        if shell.find_open {
                            if shell.find_query.is_empty() {
                                shell.find_matches = 0;
                                shell.find_active = 0;
                                shell.push_stop_find(false);
                            } else {
                                shell.push_find(true, true);
                            }
                        }
                        cx.notify();
                    }
                    InputEvent::PressEnter { shift, .. } => {
                        if shell.find_open {
                            shell.push_find(!shift, false);
                        }
                    }
                    InputEvent::Focus => shell.find_focused = true,
                    InputEvent::Blur => shell.find_focused = false,
                    _ => {}
                },
            );

        let (tasks, selected, next_tab_id, next_task_id) = match workspace {
            Some(workspace) if !workspace.tasks.is_empty() => {
                let mut max_tab: TabId = 1;
                let mut max_task: TaskId = 1;
                let mut tasks = Vec::with_capacity(workspace.tasks.len());
                for stored in workspace.tasks {
                    max_task = max_task.max(stored.id);
                    let mut tabs: Vec<TabInfo> = stored
                        .tabs
                        .into_iter()
                        .map(|tab| {
                            max_tab = max_tab.max(tab.id);
                            let mut info = TabInfo::new(tab.id, &tab.url);
                            if !tab.title.is_empty() {
                                info.title = tab.title;
                            }
                            info.private = tab.private;
                            info
                        })
                        .collect();
                    if tabs.is_empty() {
                        let id = max_tab + 1;
                        max_tab = id;
                        tabs.push(TabInfo::new(id, ""));
                    }
                    let active = stored
                        .active_tab_id
                        .and_then(|id| tabs.iter().position(|tab| tab.id == id))
                        .unwrap_or(0);
                    tasks.push(Task {
                        id: stored.id,
                        name: stored.name,
                        tabs,
                        active,
                        collapsed: stored.collapsed,
                        created_at: stored.created_at,
                        closed: stored
                            .closed
                            .into_iter()
                            .map(|closed| (closed.url, closed.title))
                            .collect(),
                    });
                }
                let selected = workspace
                    .selected_task_id
                    .and_then(|id| tasks.iter().position(|task| task.id == id))
                    .unwrap_or(0);
                (tasks, selected, max_tab + 1, max_task + 1)
            }
            _ => (
                vec![Task::new(1, "Task 1".into(), TabInfo::new(1, HOME_URL))],
                0,
                2,
                2,
            ),
        };

        let record_history = storage
            .as_ref()
            .and_then(|storage| storage.get_setting("record_history").ok().flatten())
            .map(|value| value != "false")
            .unwrap_or(true);
        let history_entries = storage
            .as_ref()
            .and_then(|storage| storage.visit_count().ok())
            .unwrap_or(0);
        let custom_bangs = storage
            .as_ref()
            .and_then(|storage| storage.get_setting("custom_bangs").ok().flatten())
            .and_then(|json| serde_json::from_str::<Vec<CustomBang>>(&json).ok())
            .unwrap_or_default();
        let bang_counts = storage
            .as_ref()
            .and_then(|storage| storage.get_setting("bang_counts").ok().flatten())
            .and_then(|json| serde_json::from_str::<BTreeMap<String, u32>>(&json).ok())
            .unwrap_or_default();

        let initial_tab = tasks[selected].tabs[tasks[selected].active].id;
        let initial_url = tasks[selected].tabs[tasks[selected].active].url.clone();
        commands
            .borrow_mut()
            .push(Command::Activate { tab: initial_tab });
        commands.borrow_mut().push(Command::Navigate {
            tab: initial_tab,
            url: if initial_url.is_empty() {
                "about:blank".into()
            } else {
                initial_url
            },
        });

        Self {
            tasks,
            selected,
            next_task_id,
            next_tab_id,
            overlay: false,
            calculator_copied: false,
            menu_open: false,
            palette_open: false,
            settings_open: false,
            record_history,
            history_entries,
            palette_query: String::new(),
            palette_pending: None,
            focus_mode: false,
            focus_warning: false,
            task_query: String::new(),
            renaming: None,
            mode: Mode::Tabs,
            query: String::new(),
            hovered_tab: None,
            hovered_place: None,
            find_open: false,
            find_query: String::new(),
            find_matches: 0,
            find_active: 0,
            find_tab: None,
            find_focused: false,
            custom_bangs,
            bang_counts,
            pending_fill: None,
            pending_bang: None,
            pending_add_bang: false,
            last_wheel_close: None,
            storage,
            persisted_signature: None,
            input,
            task_search,
            rename_input,
            palette_input,
            bang_input,
            find_input,
            commands,
            _input_subscription: subscription,
            _task_subscription: task_subscription,
            _rename_subscription: rename_subscription,
            _palette_subscription: palette_subscription,
            _bang_subscription: bang_subscription,
            _find_subscription: find_subscription,
        }
    }

    fn task(&self) -> &Task {
        &self.tasks[self.selected]
    }

    fn task_mut(&mut self) -> &mut Task {
        &mut self.tasks[self.selected]
    }

    fn tabs(&self) -> &[TabInfo] {
        &self.task().tabs
    }

    fn active_index(&self) -> usize {
        self.task().active
    }

    fn active_tab(&self) -> &TabInfo {
        &self.task().tabs[self.task().active]
    }

    fn tab_is_private(&self, id: TabId) -> bool {
        self.tasks
            .iter()
            .flat_map(|task| &task.tabs)
            .find(|tab| tab.id == id)
            .map(|tab| tab.private)
            .unwrap_or(false)
    }

    fn set_input(&self, window: &mut Window, cx: &mut Context<Self>, text: &str) {
        self.input
            .update(cx, |state, cx| state.set_value(text, window, cx));
    }

    /// Cheap structural signature used to skip redundant workspace writes.
    fn workspace_signature(&self) -> String {
        let mut signature = format!("{};", self.tasks[self.selected].id);
        for task in &self.tasks {
            signature.push_str(&format!(
                "{}:{}:{}|",
                task.id, task.name, task.tabs[task.active].id
            ));
            for tab in &task.tabs {
                signature.push_str(&format!(
                    "{}:{}:{}:{}|",
                    tab.id, tab.url, tab.title, tab.private
                ));
            }
            for (url, title) in &task.closed {
                signature.push_str(&format!("closed:{url}:{title}|"));
            }
            signature.push('#');
        }
        signature
    }

    /// Writes the task workspace when the structure, URLs or titles changed.
    fn persist_if_changed(&mut self) {
        tracing::info!(
            "workspace: persist_if_changed storage={}",
            self.storage.is_some()
        );
        if self.storage.is_none() {
            return;
        }
        let signature = self.workspace_signature();
        if self.persisted_signature.as_deref() == Some(signature.as_str()) {
            return;
        }
        let workspace = Workspace {
            tasks: self
                .tasks
                .iter()
                .map(|task| WorkspaceTask {
                    id: task.id,
                    name: task.name.clone(),
                    tabs: task
                        .tabs
                        .iter()
                        .map(|tab| WorkspaceTab {
                            id: tab.id,
                            url: tab.url.clone(),
                            title: tab.title.clone(),
                            private: tab.private,
                        })
                        .collect(),
                    active_tab_id: Some(task.tabs[task.active].id),
                    collapsed: task.collapsed,
                    created_at: task.created_at,
                    closed: task
                        .closed
                        .iter()
                        .map(|(url, title)| ClosedTab {
                            url: url.clone(),
                            title: title.clone(),
                        })
                        .collect(),
                })
                .collect(),
            selected_task_id: Some(self.tasks[self.selected].id),
        };
        if let Some(storage) = self.storage.as_mut() {
            match storage.save_workspace(&workspace) {
                Ok(()) => self.persisted_signature = Some(signature),
                Err(error) => tracing::debug!("workspace save: {error}"),
            }
        }
    }

    /// Min's custom-bang `fn`: Enter inside a places view opens the first match
    /// (`historyViewer.js` / `bookmarkManager.js`); a bare phrase appends the
    /// space Min needs before the argument. Everything else goes through the
    /// bang resolution first, then the normal URL/search behaviour.
    fn press_enter(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some((view, filter)) = parse_place_view(text) {
            let phrase = match view {
                PlaceView::History => "!history",
                PlaceView::Bookmarks => "!bookmarks",
            };
            if filter.is_empty() {
                self.bump_bang(phrase);
                self.pending_fill = Some(format!("{phrase} "));
                cx.notify();
                return;
            }
            let Some(storage) = self.storage.as_ref() else {
                return;
            };
            let rows = place_rows(view, storage, &filter, 1, now_epoch());
            if let Some(row) = rows.iter().find(|row| row.heading.is_none()) {
                let url = row.url.clone();
                self.commit_location(&url, cx);
            }
            return;
        }
        match resolve_bang(text, &self.custom_bangs) {
            Some(BangResolution::Run(command)) => {
                let phrase = text.trim().split_whitespace().next().unwrap_or_default();
                self.bump_bang(phrase);
                self.mode = Mode::Tabs;
                self.query.clear();
                self.hovered_place = None;
                self.pending_bang = Some(command);
                cx.notify();
            }
            Some(BangResolution::Fill(phrase)) => {
                self.bump_bang(phrase.trim());
                self.pending_fill = Some(phrase);
                cx.notify();
            }
            Some(BangResolution::Navigate(url)) => {
                let phrase = text.trim().split_whitespace().next().unwrap_or_default();
                self.bump_bang(phrase);
                self.commit_location(&url, cx);
            }
            None => self.commit_location(text, cx),
        }
    }

    fn bump_bang(&mut self, phrase: &str) {
        let phrase = phrase.trim();
        if phrase.is_empty() {
            return;
        }
        let entry = self.bang_counts.entry(phrase.to_string()).or_insert(0);
        *entry = entry.saturating_add(1);
        // Min decays counts past 100 so long-lived profiles stay bounded
        // (`bangsPlugin.js`).
        if *entry > 100 {
            for value in self.bang_counts.values_mut() {
                *value = ((*value as f32) * 0.8) as u32;
            }
            self.bang_counts.retain(|_, value| *value >= 2);
        }
        self.save_bang_counts();
    }

    fn save_bang_counts(&self) {
        let Some(storage) = &self.storage else {
            return;
        };
        let Ok(json) = serde_json::to_string(&self.bang_counts) else {
            return;
        };
        if let Err(error) = storage.set_setting("bang_counts", &json) {
            tracing::debug!("bang counts save: {error}");
        }
    }

    fn save_custom_bangs(&self) {
        let Some(storage) = &self.storage else {
            return;
        };
        let Ok(json) = serde_json::to_string(&self.custom_bangs) else {
            return;
        };
        if let Err(error) = storage.set_setting("custom_bangs", &json) {
            tracing::debug!("custom bangs save: {error}");
        }
    }

    /// Fills the editor from the pump (Input handlers have no window).
    fn apply_fill(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.overlay = false;
        self.mode = Mode::Search;
        self.query = text.to_string();
        self.hovered_place = None;
        self.set_input(window, cx, text);
        self.input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn run_bang_match(&mut self, row: BangMatch, window: &mut Window, cx: &mut Context<Self>) {
        self.bump_bang(&row.phrase);
        match row.action {
            BangMatchAction::Run(command) => {
                self.mode = Mode::Tabs;
                self.query.clear();
                self.hovered_place = None;
                self.run_bang_command(command, window, cx);
            }
            BangMatchAction::Fill => {
                let text = format!("{} ", row.phrase);
                self.apply_fill(&text, window, cx);
            }
        }
    }

    fn run_bang_command(
        &mut self,
        command: BangCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            BangCommand::Back => self.go_back(cx),
            BangCommand::Forward => self.go_forward(cx),
            BangCommand::NewTask => self.new_task(window, cx),
            BangCommand::AddBookmark => self.add_bookmark(cx),
            BangCommand::ClearHistory => self.clear_history(cx),
            BangCommand::Settings => self.open_settings(cx),
            BangCommand::ShowHistory => self.open_place_view(PlaceView::History, window, cx),
            BangCommand::ShowBookmarks => self.open_place_view(PlaceView::Bookmarks, window, cx),
        }
    }

    fn add_bookmark(&mut self, cx: &mut Context<Self>) {
        let url = self.active_tab().url.clone();
        if url.is_empty() || url == "about:blank" {
            return;
        }
        let title = self.active_tab().title.clone();
        if let Some(storage) = &self.storage
            && let Err(error) = storage.add_bookmark(&url, &title)
        {
            tracing::debug!("bookmark add: {error}");
        }
        cx.notify();
    }

    fn add_custom_bang(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.bang_input.read(cx).value().to_string();
        let mut parts = text.trim().splitn(2, char::is_whitespace);
        let phrase = parts
            .next()
            .unwrap_or_default()
            .trim_start_matches('!')
            .to_string();
        let redirect = parts.next().unwrap_or_default().trim().to_string();
        let bang = CustomBang {
            snippet: phrase.clone(),
            phrase,
            redirect,
        };
        if !bang.is_valid() {
            tracing::debug!("custom bang rejected: {text}");
            return;
        }
        if let Some(existing) = self
            .custom_bangs
            .iter_mut()
            .find(|entry| entry.phrase == bang.phrase)
        {
            *existing = bang;
        } else {
            self.custom_bangs.push(bang);
        }
        self.save_custom_bangs();
        self.bang_input
            .update(cx, |state, cx| state.set_value("", window, cx));
        cx.notify();
    }

    fn remove_custom_bang(&mut self, phrase: &str, cx: &mut Context<Self>) {
        self.custom_bangs.retain(|bang| bang.phrase != phrase);
        self.save_custom_bangs();
        cx.notify();
    }

    fn remove_place_entry(&mut self, view: PlaceView, url: &str, cx: &mut Context<Self>) {
        if let Some(storage) = &self.storage {
            let result = match view {
                PlaceView::History => storage.remove_history(url).map(|_| ()),
                PlaceView::Bookmarks => storage.remove_bookmark(url).map(|_| ()),
            };
            if let Err(error) = result {
                tracing::debug!("places delete: {error}");
            }
        }
        self.history_entries = self
            .storage
            .as_ref()
            .and_then(|storage| storage.visit_count().ok())
            .unwrap_or(0);
        self.hovered_place = None;
        cx.notify();
    }

    fn commit_location(&mut self, text: &str, cx: &mut Context<Self>) {
        self.close_find(cx);
        let url = normalize_location(text);
        let index = self.active_index();
        let tab = self.tabs()[index].id;
        {
            let task = self.task_mut();
            let tab_info = &mut task.tabs[index];
            tab_info.url = url.clone();
            tab_info.is_loading = true;
        }
        self.commands.borrow_mut().push(Command::Navigate {
            tab,
            url: url.clone(),
        });
        self.mode = Mode::Tabs;
        self.query.clear();
        self.calculator_copied = false;
        self.hovered_place = None;
        cx.notify();
    }

    fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.new_tab_with(false, window, cx);
    }

    fn new_private_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.new_tab_with(true, window, cx);
    }

    fn new_tab_with(&mut self, private: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked_in_focus(cx) {
            return;
        }
        self.close_find(cx);
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let task = self.task_mut();
        let mut tab = TabInfo::new(id, "");
        tab.private = private;
        if private {
            tab.title = "New Private Tab".into();
        }
        task.tabs.push(tab);
        task.active = task.tabs.len() - 1;
        self.commands
            .borrow_mut()
            .push(Command::Activate { tab: id });
        self.commands.borrow_mut().push(Command::Navigate {
            tab: id,
            url: "about:blank".into(),
        });
        self.mode = Mode::Search;
        self.query.clear();
        self.set_input(window, cx, "");
        self.input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    fn activate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.close_find(cx);
        if index >= self.tabs().len() {
            return;
        }
        if index != self.active_index() {
            let task = self.task_mut();
            task.active = index;
            let tab = task.tabs[index].id;
            self.commands.borrow_mut().push(Command::Activate { tab });
        }
        let url = self.active_tab().url.clone();
        self.set_input(window, cx, &url);
        self.mode = Mode::Tabs;
        self.query.clear();
        cx.notify();
    }

    fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs().len() {
            return;
        }
        if self.find_tab == Some(self.tabs()[index].id) {
            self.close_find(cx);
        }
        let removed = self.task_mut().tabs.remove(index);
        let tab = removed.id;
        if !removed.url.is_empty() {
            let task = self.task_mut();
            task.closed
                .push((removed.url.clone(), removed.title.clone()));
            if task.closed.len() > 25 {
                task.closed.remove(0);
            }
        }
        self.commands.borrow_mut().push(Command::Close { tab });
        if self.tabs().is_empty() {
            if self.tasks.len() > 1 {
                self.tasks.remove(self.selected);
                self.selected = self.selected.min(self.tasks.len() - 1);
                let active = self.active_tab().id;
                self.commands
                    .borrow_mut()
                    .push(Command::Activate { tab: active });
                let url = self.active_tab().url.clone();
                let target = if url.is_empty() {
                    "about:blank".to_string()
                } else {
                    url.clone()
                };
                self.commands.borrow_mut().push(Command::Navigate {
                    tab: active,
                    url: target,
                });
                self.set_input(window, cx, &url);
                cx.notify();
            } else {
                self.new_tab(window, cx);
            }
            return;
        }
        let task = self.task_mut();
        if index <= task.active {
            task.active = task.active.saturating_sub(1);
        }
        let active = self.active_tab().id;
        self.commands
            .borrow_mut()
            .push(Command::Activate { tab: active });
        let url = self.active_tab().url.clone();
        self.set_input(window, cx, &url);
        cx.notify();
    }

    /// Reorder tabs (Min dragula drop handler): keeps the active tab selected.
    fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let task = self.task_mut();
        if from >= task.tabs.len() || to >= task.tabs.len() || from == to {
            return;
        }
        let active_id = task.tabs[task.active].id;
        let tab = task.tabs.remove(from);
        task.tabs.insert(to, tab);
        task.active = task
            .tabs
            .iter()
            .position(|tab| tab.id == active_id)
            .unwrap_or(0);
        cx.notify();
    }

    fn move_tab_left(&mut self, cx: &mut Context<Self>) {
        let active = self.active_index();
        if active > 0 {
            self.move_tab(active, active - 1, cx);
        }
    }

    /// Moves a tab from one task to another (Min drag-between-task containers).
    /// The tab is appended to the destination; an emptied source keeps a new tab.
    fn move_tab_across(
        &mut self,
        from_task_id: TaskId,
        from_index: usize,
        to_task_id: TaskId,
        to_index: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        if from_task_id == to_task_id {
            if let Some(target) = to_index {
                self.move_tab(
                    from_index,
                    target.min(self.tabs().len().saturating_sub(1)),
                    cx,
                );
            }
            return;
        }
        let Some(from_pos) = self.tasks.iter().position(|task| task.id == from_task_id) else {
            return;
        };
        let Some(to_pos) = self.tasks.iter().position(|task| task.id == to_task_id) else {
            return;
        };
        if from_index >= self.tasks[from_pos].tabs.len() {
            return;
        }
        let was_selected = from_pos == self.selected;
        let old_active = self.tasks[from_pos].active;
        let tab = self.tasks[from_pos].tabs.remove(from_index);
        let moved_id = tab.id;

        let source = &mut self.tasks[from_pos];
        if source.tabs.is_empty() {
            let id = self.next_tab_id;
            self.next_tab_id += 1;
            source.tabs.push(TabInfo::new(id, ""));
            source.active = 0;
        } else if from_index < source.active {
            source.active -= 1;
        } else if source.active >= source.tabs.len() {
            source.active = source.tabs.len() - 1;
        }

        let destination = &mut self.tasks[to_pos];
        let insert_at = to_index
            .map(|index| index.min(destination.tabs.len()))
            .unwrap_or(destination.tabs.len());
        destination.tabs.insert(insert_at, tab);

        if was_selected && from_index == old_active {
            let source = &self.tasks[from_pos];
            let new_active = source.tabs[source.active].id;
            let url = source.tabs[source.active].url.clone();
            let target = if url.is_empty() {
                "about:blank".to_string()
            } else {
                url
            };
            self.commands
                .borrow_mut()
                .push(Command::Close { tab: moved_id });
            self.commands
                .borrow_mut()
                .push(Command::Activate { tab: new_active });
            self.commands.borrow_mut().push(Command::Navigate {
                tab: new_active,
                url: target,
            });
        }
        cx.notify();
    }

    fn move_tab_right(&mut self, cx: &mut Context<Self>) {
        let active = self.active_index();
        if active + 1 < self.tabs().len() {
            self.move_tab(active, active + 1, cx);
        }
    }

    /// Min closes a tab when its wheel scrolls down past ~65 px (no modifiers,
    /// 900 ms debounce) — `js/navbar/tabBar.js`.
    fn maybe_wheel_close(
        &mut self,
        index: usize,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scrolled = match event.delta {
            gpui_kit::ScrollDelta::Pixels(delta) => {
                let y: f32 = delta.y.into();
                y > 65.
            }
            gpui_kit::ScrollDelta::Lines(delta) => delta.y > 3.,
        };
        if !scrolled
            || event.modifiers.alt
            || event.modifiers.control
            || event.modifiers.platform
            || event.modifiers.shift
        {
            return;
        }
        let now = std::time::Instant::now();
        if let Some(last) = self.last_wheel_close {
            if now.duration_since(last).as_millis() < 900 {
                return;
            }
        }
        self.last_wheel_close = Some(now);
        self.close_tab(index, window, cx);
    }

    fn focus_location(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_find(cx);
        let url = self.active_tab().url.clone();
        self.overlay = false;
        self.mode = Mode::Search;
        self.query = url.clone();
        self.set_input(window, cx, &url);
        self.input.update(cx, |state, cx| {
            state.focus(window, cx);
            state.select_all(window, cx);
        });
        cx.notify();
    }

    /// Min's `showHistory` / `showBookmarks` shortcuts and menu items put the
    /// phrase into the editor without selecting it (`tabEditor.show(tab, text)`).
    fn open_place_view(&mut self, view: PlaceView, window: &mut Window, cx: &mut Context<Self>) {
        self.close_find(cx);
        let phrase = match view {
            PlaceView::History => "!history ",
            PlaceView::Bookmarks => "!bookmarks ",
        };
        self.overlay = false;
        self.mode = Mode::Search;
        self.query = phrase.to_string();
        self.hovered_place = None;
        self.set_input(window, cx, phrase);
        self.input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    /// Min's Cmd+F / Edit → Find (`js/findinpage.js`): focus the field, select
    /// the old query and re-run it on the active tab.
    fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode == Mode::Search {
            self.mode = Mode::Tabs;
            self.query.clear();
        }
        self.menu_open = false;
        self.palette_open = false;
        self.settings_open = false;
        self.overlay = false;
        let tab = self.active_tab().id;
        if self.find_tab != Some(tab) {
            self.find_tab = Some(tab);
        }
        // Min clears the counter until the new search reports back.
        self.find_matches = 0;
        self.find_active = 0;
        self.find_open = true;
        self.find_input.update(cx, |state, cx| {
            state.focus(window, cx);
            state.select_all(window, cx);
        });
        if !self.find_query.is_empty() {
            self.push_find(true, true);
        }
        cx.notify();
    }

    fn close_find(&mut self, cx: &mut Context<Self>) {
        if !self.find_open {
            return;
        }
        self.push_stop_find(true);
        self.find_open = false;
        self.find_tab = None;
        self.find_matches = 0;
        self.find_active = 0;
        cx.notify();
    }

    fn push_find(&mut self, forward: bool, fresh: bool) {
        let Some(tab) = self.find_tab else {
            return;
        };
        self.commands.borrow_mut().push(Command::Find {
            tab,
            query: self.find_query.clone(),
            forward,
            find_next: !fresh,
        });
    }

    fn push_stop_find(&mut self, keep_selection: bool) {
        let Some(tab) = self.find_tab else {
            return;
        };
        self.commands.borrow_mut().push(Command::StopFind {
            tab,
            keep_selection,
        });
    }

    fn find_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        if !self.find_open {
            return;
        }
        self.push_find(forward, false);
        cx.notify();
    }

    fn dismiss_search(&mut self, cx: &mut Context<Self>) {
        if self.mode == Mode::Search {
            self.mode = Mode::Tabs;
            self.query.clear();
            cx.notify();
        }
    }

    fn go_back(&mut self, cx: &mut Context<Self>) {
        self.close_find(cx);
        let tab = self.active_tab().id;
        self.commands.borrow_mut().push(Command::Back { tab });
        cx.notify();
    }

    fn go_forward(&mut self, cx: &mut Context<Self>) {
        self.close_find(cx);
        let tab = self.active_tab().id;
        self.commands.borrow_mut().push(Command::Forward { tab });
        cx.notify();
    }

    fn next_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.tabs().len();
        if count > 1 {
            let next = (self.active_index() + 1) % count;
            self.activate(next, window, cx);
        }
    }

    fn prev_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.tabs().len();
        if count > 1 {
            let prev = (self.active_index() + count - 1) % count;
            self.activate(prev, window, cx);
        }
    }

    fn select_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(0, window, cx);
    }

    fn select_last(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.tabs().len().saturating_sub(1);
        self.activate(last, window, cx);
    }

    /// Min's restoreTab: pop the closed-tab history and reopen it inactive-free.
    fn restore_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked_in_focus(cx) {
            return;
        }
        let Some((url, title)) = self.task_mut().closed.pop() else {
            return;
        };
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let mut tab = TabInfo::new(id, &url);
        if !title.is_empty() {
            tab.title = title;
        }
        let task = self.task_mut();
        task.tabs.push(tab);
        task.active = task.tabs.len() - 1;
        self.commands
            .borrow_mut()
            .push(Command::Activate { tab: id });
        self.commands.borrow_mut().push(Command::Navigate {
            tab: id,
            url: url.clone(),
        });
        self.mode = Mode::Tabs;
        self.query.clear();
        self.set_input(window, cx, &url);
        cx.notify();
    }

    fn new_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked_in_focus(cx) {
            return;
        }
        self.close_find(cx);
        let previous = self.active_tab().id;
        let task_id = self.next_task_id;
        self.next_task_id += 1;
        let tab_id = self.next_tab_id;
        self.next_tab_id += 1;
        let name = format!("Task {}", self.tasks.len() + 1);
        self.tasks
            .push(Task::new(task_id, name, TabInfo::new(tab_id, "")));
        self.selected = self.tasks.len() - 1;
        self.commands
            .borrow_mut()
            .push(Command::Close { tab: previous });
        self.commands
            .borrow_mut()
            .push(Command::Activate { tab: tab_id });
        self.commands.borrow_mut().push(Command::Navigate {
            tab: tab_id,
            url: "about:blank".into(),
        });
        self.overlay = false;
        self.mode = Mode::Search;
        self.query.clear();
        self.set_input(window, cx, "");
        self.input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    /// Switches tasks like Min's `switchToTask`, keeping one live CEF view.
    fn select_task(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tasks.len() {
            return;
        }
        self.close_find(cx);
        if index != self.selected {
            let previous = self.active_tab().id;
            self.selected = index;
            let active = self.active_tab().id;
            self.commands
                .borrow_mut()
                .push(Command::Close { tab: previous });
            self.commands
                .borrow_mut()
                .push(Command::Activate { tab: active });
            let url = self.active_tab().url.clone();
            let target = if url.is_empty() {
                "about:blank".to_string()
            } else {
                url.clone()
            };
            self.commands.borrow_mut().push(Command::Navigate {
                tab: active,
                url: target,
            });
            self.set_input(window, cx, &url);
        }
        self.mode = Mode::Tabs;
        self.overlay = false;
        self.query.clear();
        cx.notify();
    }

    fn next_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked_in_focus(cx) {
            return;
        }
        if self.tasks.len() > 1 {
            let next = (self.selected + 1) % self.tasks.len();
            self.select_task(next, window, cx);
        }
    }

    fn prev_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked_in_focus(cx) {
            return;
        }
        if self.tasks.len() > 1 {
            let prev = (self.selected + self.tasks.len() - 1) % self.tasks.len();
            self.select_task(prev, window, cx);
        }
    }

    fn delete_task(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked_in_focus(cx) {
            return;
        }
        if index >= self.tasks.len() {
            return;
        }
        let was_selected = index == self.selected;
        let removed = self.tasks.remove(index);
        if was_selected {
            self.commands.borrow_mut().push(Command::Close {
                tab: removed.tabs[removed.active].id,
            });
        }
        if self.tasks.is_empty() {
            let tab_id = self.next_tab_id;
            self.next_tab_id += 1;
            let task_id = self.next_task_id;
            self.next_task_id += 1;
            self.tasks.push(Task::new(
                task_id,
                "Task 1".into(),
                TabInfo::new(tab_id, ""),
            ));
            self.selected = 0;
            self.commands
                .borrow_mut()
                .push(Command::Activate { tab: tab_id });
            self.commands.borrow_mut().push(Command::Navigate {
                tab: tab_id,
                url: "about:blank".into(),
            });
            self.set_input(window, cx, "");
            self.mode = Mode::Search;
        } else if was_selected {
            self.selected = index.min(self.tasks.len() - 1);
            let active = self.active_tab().id;
            self.commands
                .borrow_mut()
                .push(Command::Activate { tab: active });
            let url = self.active_tab().url.clone();
            let target = if url.is_empty() {
                "about:blank".to_string()
            } else {
                url.clone()
            };
            self.commands.borrow_mut().push(Command::Navigate {
                tab: active,
                url: target,
            });
            self.set_input(window, cx, &url);
        } else if index < self.selected {
            self.selected -= 1;
        }
        cx.notify();
    }

    /// Min's `focusMode.warn()`: focus mode blocks actions that create tabs or
    /// switch tasks. Returns true when the action was blocked.
    fn blocked_in_focus(&mut self, cx: &mut Context<Self>) -> bool {
        if self.focus_mode {
            self.focus_warning = true;
            cx.notify();
            true
        } else {
            false
        }
    }

    fn toggle_menu(&mut self, cx: &mut Context<Self>) {
        self.menu_open = !self.menu_open;
        if self.menu_open {
            self.mode = Mode::Tabs;
            self.query.clear();
            self.overlay = false;
            self.focus_warning = false;
        }
        cx.notify();
    }

    fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_find(cx);
        if self.palette_open {
            self.close_palette(cx);
            return;
        }
        self.palette_open = true;
        self.palette_query.clear();
        self.palette_input
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.palette_input
            .update(cx, |state, cx| state.focus(window, cx));
        self.menu_open = false;
        self.overlay = false;
        self.mode = Mode::Tabs;
        self.query.clear();
        cx.notify();
    }

    fn close_palette(&mut self, cx: &mut Context<Self>) {
        if self.palette_open {
            self.palette_open = false;
            self.palette_query.clear();
            cx.notify();
        }
    }

    fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.close_find(cx);
        self.settings_open = true;
        self.menu_open = false;
        self.palette_open = false;
        self.overlay = false;
        self.mode = Mode::Tabs;
        self.query.clear();
        self.history_entries = self
            .storage
            .as_ref()
            .and_then(|storage| storage.visit_count().ok())
            .unwrap_or(0);
        cx.notify();
    }

    fn close_settings(&mut self, cx: &mut Context<Self>) {
        if self.settings_open {
            self.settings_open = false;
            cx.notify();
        }
    }

    fn toggle_record_history(&mut self, cx: &mut Context<Self>) {
        self.record_history = !self.record_history;
        if let Some(storage) = &self.storage {
            let value = if self.record_history { "true" } else { "false" };
            if let Err(error) = storage.set_setting("record_history", value) {
                tracing::debug!("settings save: {error}");
            }
        }
        cx.notify();
    }

    fn clear_history(&mut self, cx: &mut Context<Self>) {
        if let Some(storage) = &self.storage
            && let Err(error) = storage.clear_history()
        {
            tracing::debug!("history clear: {error}");
        }
        self.history_entries = 0;
        cx.notify();
    }

    fn run_palette(
        &mut self,
        command: PaletteCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.palette_open = false;
        self.palette_query.clear();
        match command {
            PaletteCommand::NewTab => self.new_tab(window, cx),
            PaletteCommand::NewPrivateTab => self.new_private_tab(window, cx),
            PaletteCommand::NewTask => self.new_task(window, cx),
            PaletteCommand::Bookmark => self.toggle_bookmark(cx),
            PaletteCommand::ShowBookmarks => self.open_place_view(PlaceView::Bookmarks, window, cx),
            PaletteCommand::ShowHistory => self.open_place_view(PlaceView::History, window, cx),
            PaletteCommand::Find => self.open_find(window, cx),
            PaletteCommand::Reload => self.reload(cx),
            PaletteCommand::CloseTab => {
                let index = self.active_index();
                self.close_tab(index, window, cx);
            }
            PaletteCommand::ToggleFocus => {
                let enabled = !self.focus_mode;
                self.set_focus_mode(enabled, cx);
            }
            PaletteCommand::TaskSheet => self.toggle_overlay(window, cx),
            PaletteCommand::NextTask => self.next_task(window, cx),
            PaletteCommand::PrevTask => self.prev_task(window, cx),
            PaletteCommand::NextTab => self.next_tab(window, cx),
            PaletteCommand::PrevTab => self.prev_tab(window, cx),
            PaletteCommand::Quit => cx.quit(),
        }
        cx.notify();
    }

    fn set_focus_mode(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.focus_mode = enabled;
        cx.set_menus(build_menus(enabled));
        self.menu_open = false;
        if enabled {
            self.overlay = false;
            self.mode = Mode::Tabs;
            self.query.clear();
        }
        cx.notify();
    }

    fn toggle_bookmark(&mut self, cx: &mut Context<Self>) {
        let url = self.active_tab().url.clone();
        if url.is_empty() || url == "about:blank" {
            return;
        }
        let title = self.active_tab().title.clone();
        let Some(storage) = self.storage.as_ref() else {
            return;
        };
        match storage.is_bookmarked(&url) {
            Ok(true) => {
                if let Err(error) = storage.remove_bookmark(&url) {
                    tracing::debug!("bookmark remove: {error}");
                }
            }
            Ok(false) => {
                if let Err(error) = storage.add_bookmark(&url, &title) {
                    tracing::debug!("bookmark add: {error}");
                }
            }
            Err(error) => tracing::debug!("bookmark check: {error}"),
        }
        cx.notify();
    }

    fn toggle_collapse(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(task) = self.tasks.get_mut(index) {
            task.collapsed = !task.collapsed;
            cx.notify();
        }
    }

    fn start_rename(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(task) = self.tasks.get(index) else {
            return;
        };
        let name = task.name.clone();
        self.renaming = Some(index);
        self.rename_input.update(cx, |state, cx| {
            state.set_value(name, window, cx);
            state.focus(window, cx);
            state.select_all(window, cx);
        });
        cx.notify();
    }

    fn commit_rename(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.renaming.take() {
            let value = self.rename_input.read(cx).value().to_string();
            let value = value.trim();
            if !value.is_empty()
                && let Some(task) = self.tasks.get_mut(index)
            {
                task.name = value.to_string();
            }
        }
        cx.notify();
    }

    fn toggle_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.overlay && self.blocked_in_focus(cx) {
            return;
        }
        if !self.overlay {
            self.close_find(cx);
        }
        self.overlay = !self.overlay;
        self.renaming = None;
        self.task_query.clear();
        self.task_search
            .update(cx, |state, cx| state.set_value("", window, cx));
        if self.overlay {
            self.mode = Mode::Tabs;
            self.query.clear();
            self.task_search
                .update(cx, |state, cx| state.focus(window, cx));
        }
        cx.notify();
    }

    /// Esc: close the editor, otherwise stop the page load (Min default keymap).
    fn stop_or_dismiss(&mut self, cx: &mut Context<Self>) {
        if self.settings_open {
            self.close_settings(cx);
            return;
        }
        if self.focus_warning {
            self.focus_warning = false;
            cx.notify();
            return;
        }
        if self.menu_open {
            self.menu_open = false;
            cx.notify();
            return;
        }
        if self.palette_open {
            self.close_palette(cx);
            return;
        }
        if self.find_open {
            self.close_find(cx);
            return;
        }
        if self.renaming.is_some() {
            self.renaming = None;
            cx.notify();
            return;
        }
        if self.overlay {
            self.overlay = false;
            self.task_query.clear();
            cx.notify();
            return;
        }
        if self.mode == Mode::Search {
            self.dismiss_search(cx);
            return;
        }
        let index = self.active_index();
        let tab = self.tabs()[index].id;
        self.task_mut().tabs[index].is_loading = false;
        self.commands.borrow_mut().push(Command::Stop { tab });
        cx.notify();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.close_find(cx);
        let index = self.active_index();
        let tab = self.tabs()[index].id;
        self.task_mut().tabs[index].is_loading = true;
        self.commands.borrow_mut().push(Command::Reload { tab });
        cx.notify();
    }

    fn apply(&mut self, event: BrowserEvent) {
        let (tab_id, state) = match event {
            BrowserEvent::FindResult {
                tab_id,
                count,
                active,
            } => {
                if self.find_open && self.find_tab == Some(tab_id) {
                    self.find_matches = count;
                    self.find_active = active;
                }
                return;
            }
            BrowserEvent::NavigationChanged { tab_id, state } => (tab_id, Some(state)),
            BrowserEvent::LoadFinished { tab_id } => (tab_id, None),
            BrowserEvent::LoadFailed { .. } => return,
        };
        let mut found = None;
        for task in &mut self.tasks {
            if let Some(tab) = task.tabs.iter_mut().find(|tab| tab.id == tab_id) {
                found = Some(tab);
                break;
            }
        }
        let Some(tab) = found else {
            return;
        };
        if let Some(state) = state {
            if !state.url.is_empty() && state.url != "about:blank" {
                tab.url = state.url;
            }
            if !state.title.is_empty() {
                tab.title = state.title;
            }
            tab.is_loading = state.is_loading;
            tab.can_go_back = state.can_go_back;
            tab.can_go_forward = state.can_go_forward;
        } else {
            tab.is_loading = false;
            if !tab.private
                && self.record_history
                && let Some(storage) = &self.storage
                && let Err(error) = storage.record_visit(&tab.url, &tab.title)
            {
                tracing::debug!("history: {error}");
            }
        }
    }
}

fn menu_row(
    id: &'static str,
    label: impl Into<SharedString>,
    shortcut: &'static str,
) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .h(px(32.))
        .px(px(10.))
        .rounded(px(4.))
        .text_size(px(14.))
        .hover(|style| style.bg(rgb(HOVER_BG)))
        .child(label)
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(TEXT_DIM))
                .child(shortcut),
        )
}

fn icon_button(id: &'static str, glyph: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .size(px(36.))
        .rounded(px(6.))
        .text_color(rgb(TEXT))
        .text_size(px(16.))
        .hover(|style| style.bg(rgb(HOVER_BG)))
        .child(glyph)
}

impl Shell {
    fn titlebar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let active = self.active_index();
        let mode = self.mode;
        let hovered = self.hovered_tab;
        let current_task_id = self.task().id;

        let middle = match mode {
            Mode::Tabs => {
                let tabs: Vec<AnyElement> = self
                    .tabs()
                    .iter()
                    .enumerate()
                    .map(|(index, tab)| {
                        let label = if tab.is_loading {
                            format!("{}…", tab.title)
                        } else {
                            tab.title.clone()
                        };
                        let bookmarked = self
                            .storage
                            .as_ref()
                            .and_then(|storage| storage.is_bookmarked(&tab.url).ok())
                            .unwrap_or(false);
                        let marker = if tab.private {
                            "⊘"
                        } else if bookmarked {
                            "★"
                        } else {
                            ""
                        };
                        let label = if !marker.is_empty() && !label.is_empty() {
                            format!("{marker} {label}")
                        } else {
                            label
                        };
                        let is_active = index == active;
                        // Min: clicking the active tab opens the tab editor; the close
                        // button appears on hover and middle-click closes any tab.
                        let mut cell = div()
                            .id(("tab", index))
                            .flex()
                            .flex_1()
                            .min_w(px(if is_active { 168. } else { 125. }))
                            .h_full()
                            .items_center()
                            .gap(px(6.))
                            .px(px(8.))
                            .bg(rgb(if is_active {
                                TAB_ACTIVE_BG
                            } else if hovered == Some(index) {
                                TAB_HOVER_BG
                            } else {
                                CHROME_BG
                            }))
                            .text_size(px(14.))
                            .text_color(rgb(TEXT))
                            .cursor_pointer()
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                if index == shell.active_index() {
                                    shell.focus_location(window, cx);
                                } else {
                                    shell.activate(index, window, cx);
                                }
                            }))
                            .on_mouse_down(
                                MouseButton::Middle,
                                cx.listener(move |shell, _, window, cx| {
                                    shell.close_tab(index, window, cx)
                                }),
                            )
                            .on_hover(cx.listener(move |shell, hovered: &bool, _window, cx| {
                                let target = if *hovered { Some(index) } else { None };
                                if shell.hovered_tab != target {
                                    shell.hovered_tab = target;
                                    cx.notify();
                                }
                            }))
                            .on_drag(
                                DraggedTab {
                                    task: current_task_id,
                                    from: index,
                                    title: label.clone(),
                                },
                                move |dragged: &DraggedTab, _offset, _window, cx| {
                                    let title = dragged.title.clone();
                                    cx.new(|_| DragGhost { title })
                                },
                            )
                            .on_drop(cx.listener(
                                move |shell, dragged: &DraggedTab, _window, cx| {
                                    shell.move_tab(dragged.from, index, cx)
                                },
                            ))
                            .on_scroll(cx.listener(
                                move |shell, event: &ScrollEvent, window, cx| {
                                    shell.maybe_wheel_close(index, event, window, cx)
                                },
                            ))
                            .child(div().flex_1().overflow_hidden().child(label));
                        if hovered == Some(index) {
                            cell = cell.child(
                                div()
                                    .id(("tab-close", index))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(18.))
                                    .rounded(px(4.))
                                    .text_size(px(13.))
                                    .text_color(rgb(TEXT_DIM))
                                    .hover(|style| style.bg(rgb(HOVER_BG)))
                                    .on_click(cx.listener(move |shell, _, window, cx| {
                                        shell.close_tab(index, window, cx)
                                    }))
                                    .child("×"),
                            );
                        }
                        cell.into_any_element()
                    })
                    .collect();

                div()
                    .flex()
                    .flex_1()
                    .h_full()
                    .items_center()
                    .child({
                        let mut nav = div().flex().items_center().h_full();
                        if !self.focus_mode {
                            nav = nav.child(
                                div()
                                    .id("back")
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .w(px(32.))
                                    .h_full()
                                    .text_color(rgb(if self.active_tab().can_go_back {
                                        TEXT
                                    } else {
                                        0xd6d6d6
                                    }))
                                    .text_size(px(20.))
                                    .on_click(
                                        cx.listener(|shell, _, _window, cx| shell.go_back(cx)),
                                    )
                                    .child("‹"),
                            );
                            if self.active_tab().can_go_forward {
                                nav =
                                    nav.child(
                                        div()
                                            .id("forward")
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .w(px(32.))
                                            .h_full()
                                            .text_size(px(20.))
                                            .on_click(cx.listener(|shell, _, _window, cx| {
                                                shell.go_forward(cx)
                                            }))
                                            .child("›"),
                                    );
                            }
                        }
                        nav
                    })
                    .children(tabs)
            }
            Mode::Search => div().flex().flex_1().h_full().items_center().child(
                div()
                    .flex()
                    .flex_1()
                    .h_full()
                    .items_center()
                    .px(px(8.))
                    .child(
                        Input::new(&self.input)
                            .appearance(false)
                            .bordered(false)
                            .with_size(Size::Large),
                    ),
            ),
        };

        div()
            .flex_none()
            .h(px(TITLEBAR_HEIGHT))
            .flex()
            .items_center()
            .pl(px(TITLEBAR_LEFT_INSET))
            .bg(rgb(CHROME_BG))
            .border_b_1()
            .border_color(rgb(BORDER))
            .window_control_area(WindowControlArea::Drag)
            .child(middle)
            .child(div().flex().items_center().gap(px(2.)).child({
                let mut actions = div().flex().items_center().gap(px(2.));
                if !self.focus_mode {
                    actions =
                        actions.child(icon_button("new-tab", "+").text_size(px(22.)).on_click(
                            cx.listener(|shell, _, window, cx| shell.new_tab(window, cx)),
                        ));
                    actions = actions.child(icon_button("tasks", "≡").text_size(px(18.)).on_click(
                        cx.listener(|shell, _, window, cx| shell.toggle_overlay(window, cx)),
                    ));
                }
                actions = actions.child(
                    icon_button("menu", "⋯")
                        .text_size(px(18.))
                        .on_click(cx.listener(|shell, _, _window, cx| shell.toggle_menu(cx))),
                );
                actions
            }))
            .into_any_element()
    }

    fn search_overlay(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.mode != Mode::Search {
            return None;
        }
        if let Some((view, filter)) = parse_place_view(&self.query) {
            return self.place_view_panel(view, &filter, cx);
        }
        if let Some(panel) = self.bang_autocomplete_panel(cx) {
            return Some(panel);
        }
        let query = self.query.trim().to_string();
        let empty = query.is_empty();
        // A recognized `!phrase` suppresses the "search the web" row; Min's
        // bangs section owns the results for those inputs.
        let bang_mode = resolve_bang(&query, &self.custom_bangs).is_some();

        let open_tabs: Vec<Suggestion> = self
            .tabs()
            .iter()
            .filter(|tab| !tab.private && !tab.url.is_empty() && tab.url != "about:blank")
            .map(|tab| Suggestion {
                title: tab.title.clone(),
                url: tab.url.clone(),
                kind: SuggestionKind::OpenTab,
            })
            .collect();
        let calculator_plugin = CalculatorPlugin;
        let history_plugin = HistoryPlugin {
            storage: self.storage.as_ref(),
        };
        let bookmark_plugin = BookmarkPlugin {
            storage: self.storage.as_ref(),
        };
        let tabs_plugin = OpenTabsPlugin { tabs: &open_tabs };
        let bang_plugin = BangPlugin;
        let custom_bang_plugin = CustomBangPlugin {
            custom: &self.custom_bangs,
        };
        let search_plugin = SearchPlugin;
        let mut plugins: Vec<&dyn SuggestionPlugin> = vec![
            &calculator_plugin,
            &history_plugin,
            &bookmark_plugin,
            &tabs_plugin,
            &bang_plugin,
            &custom_bang_plugin,
        ];
        if !bang_mode {
            plugins.push(&search_plugin);
        }
        let results = collect(&plugins, &query, if empty { 5 } else { 6 });
        if results.is_empty() {
            return None;
        }

        let mut rows: Vec<AnyElement> = Vec::new();
        for (index, suggestion) in results.iter().enumerate() {
            let row = if suggestion.kind == SuggestionKind::Calculator {
                let copied = self.calculator_copied;
                div()
                    .id(("suggest-calc", index))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(40.))
                    .px(px(9.))
                    .hover(|style| style.bg(rgb(HOVER_BG)))
                    .on_click(cx.listener({
                        let title = suggestion.title.clone();
                        move |shell, _, _window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(title.clone()));
                            shell.calculator_copied = true;
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .w(px(16.))
                            .text_size(px(13.))
                            .text_color(rgb(TEXT_DIM))
                            .child("="),
                    )
                    .child(div().text_size(px(15.)).child(suggestion.title.clone()))
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(rgb(TEXT_DIM))
                            .child(if copied { "Copied!" } else { "Click to copy" }),
                    )
            } else if matches!(
                suggestion.kind,
                SuggestionKind::Search | SuggestionKind::Bang
            ) {
                div()
                    .id(("suggest-search", index))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(40.))
                    .px(px(9.))
                    .hover(|style| style.bg(rgb(HOVER_BG)))
                    .on_click(cx.listener({
                        let url = suggestion.url.clone();
                        move |shell, _, _window, cx| shell.commit_location(&url, cx)
                    }))
                    .child(
                        div()
                            .w(px(16.))
                            .text_size(px(13.))
                            .text_color(rgb(TEXT_DIM))
                            .child("⌕"),
                    )
                    .child(div().text_size(px(15.)).child(suggestion.title.clone()))
            } else {
                let mut url_cell = div().flex().items_center().gap(px(6.));
                if suggestion.kind == SuggestionKind::Bookmark {
                    url_cell = url_cell.child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(TEXT_DIM))
                            .child("★"),
                    );
                }
                url_cell = url_cell.child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(suggestion.url.clone()),
                );
                div()
                    .id(("suggest-place", index))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .h(px(40.))
                    .px(px(9.))
                    .hover(|style| style.bg(rgb(HOVER_BG)))
                    .on_click(cx.listener({
                        let url = suggestion.url.clone();
                        move |shell, _, _window, cx| shell.commit_location(&url, cx)
                    }))
                    .child(url_cell)
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .text_size(px(15.))
                            .text_color(rgb(TEXT_DIM))
                            .child(suggestion.title.clone()),
                    )
            };
            rows.push(row.into_any_element());
        }

        if let Some(first) = results.iter().find(|suggestion| {
            matches!(
                suggestion.kind,
                SuggestionKind::History | SuggestionKind::Bookmark | SuggestionKind::OpenTab
            )
        }) {
            let title = if first.title.is_empty() {
                first.url.clone()
            } else {
                first.title.clone()
            };
            rows.push(
                div()
                    .id("suggest-preview")
                    .cursor_pointer()
                    .flex()
                    .gap(px(12.))
                    .px(px(9.))
                    .py(px(8.))
                    .hover(|style| style.bg(rgb(HOVER_BG)))
                    .on_click(cx.listener({
                        let url = first.url.clone();
                        move |shell, _, _window, cx| shell.commit_location(&url, cx)
                    }))
                    .child(
                        div()
                            .flex_none()
                            .w(px(60.))
                            .h(px(40.))
                            .rounded(px(4.))
                            .bg(rgb(0xdfe3e8)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .child(div().text_size(px(15.)).child(title))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(rgb(TEXT_DIM))
                                    .child(first.url.clone()),
                            ),
                    )
                    .into_any_element(),
            );
        }

        Some(
            div()
                .absolute()
                .top(px(TITLEBAR_HEIGHT))
                .left_0()
                .right_0()
                .bg(rgb(PAGE_BG))
                .border_b_1()
                .border_color(rgb(BORDER))
                .pt(px(4.))
                .pb(px(8.))
                .pl(px(52.))
                .pr(px(16.))
                .occlude()
                .children(rows)
                .into_any_element(),
        )
    }
}

impl Shell {
    /// Min's `#findinpage-bar` (`css/findinpage.css`): full-width 35 px row over
    /// the page with the query field, match counter, prev/next and close.
    fn find_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.find_open {
            return None;
        }
        let matches = self.find_matches;
        // Chromium reports 0 as the active ordinal for a fresh search until the
        // next/previous step; Min's counter always shows a 1-based match.
        let active = if matches > 0 {
            self.find_active.max(1)
        } else {
            0
        };
        let counter = if matches == 1 {
            format!("{active} of {matches} match")
        } else {
            format!("{active} of {matches} matches")
        };
        Some(
            div()
                .id("find-bar")
                .absolute()
                .top(px(CHROME_HEIGHT))
                .left_0()
                .right_0()
                .h(px(36.))
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(8.))
                .bg(rgb(PAGE_BG))
                .border_b_1()
                .border_color(rgb(BORDER))
                .occlude()
                .child(
                    div().flex().flex_1().items_center().child(
                        Input::new(&self.find_input)
                            .appearance(false)
                            .bordered(false)
                            .with_size(Size::Small),
                    ),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(13.))
                        .text_color(rgb(TEXT_DIM))
                        .child(counter),
                )
                .child(
                    icon_button("find-prev", "↑")
                        .size(px(28.))
                        .text_size(px(16.))
                        .on_click(cx.listener(|shell, _, _window, cx| shell.find_step(false, cx))),
                )
                .child(
                    icon_button("find-next", "↓")
                        .size(px(28.))
                        .text_size(px(16.))
                        .on_click(cx.listener(|shell, _, _window, cx| shell.find_step(true, cx))),
                )
                .child(
                    icon_button("find-close", "×")
                        .size(px(28.))
                        .text_size(px(16.))
                        .on_click(cx.listener(|shell, _, _window, cx| shell.close_find(cx))),
                )
                .into_any_element(),
        )
    }
}

impl Shell {
    /// Min's `!` autocomplete (`bangsPlugin.js`): built-in search bangs, command
    /// bangs and custom bangs, most-used first.
    fn bang_autocomplete_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let matches = bang_autocomplete(&self.query, &self.custom_bangs, &self.bang_counts, 8);
        if matches.is_empty() {
            return None;
        }
        let rows: Vec<AnyElement> = matches
            .into_iter()
            .enumerate()
            .map(|(index, row)| {
                let phrase = row.phrase.clone();
                let title = row.title.clone();
                let clicked = row.clone();
                div()
                    .id(("bang-row", index))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(40.))
                    .px(px(9.))
                    .hover(|style| style.bg(rgb(HOVER_BG)))
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.run_bang_match(clicked.clone(), window, cx)
                    }))
                    .child(
                        div()
                            .w(px(16.))
                            .text_size(px(13.))
                            .text_color(rgb(TEXT_DIM))
                            .child("!"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .text_size(px(15.))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(rgb(TEXT_DIM))
                            .child(phrase),
                    )
                    .into_any_element()
            })
            .collect();
        Some(
            div()
                .absolute()
                .top(px(TITLEBAR_HEIGHT))
                .left_0()
                .right_0()
                .bg(rgb(PAGE_BG))
                .border_b_1()
                .border_color(rgb(BORDER))
                .pt(px(4.))
                .pb(px(8.))
                .pl(px(52.))
                .pr(px(16.))
                .occlude()
                .children(rows)
                .into_any_element(),
        )
    }
}

impl Shell {
    /// Min's `!history` / `!bookmarks` lists (`historyViewer.js`,
    /// `bookmarkManager.js`): relative-date headings, title + URL rows, a hover
    /// delete button and click-to-open.
    fn place_view_panel(
        &mut self,
        view: PlaceView,
        filter: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let storage = self.storage.as_ref()?;
        let rows = place_rows(view, storage, filter, PLACE_VIEW_LIMIT, now_epoch());
        if rows.is_empty() {
            return None;
        }
        let marked: Vec<bool> = match view {
            PlaceView::History => rows
                .iter()
                .map(|row| {
                    row.heading.is_none() && storage.is_bookmarked(&row.url).unwrap_or(false)
                })
                .collect(),
            PlaceView::Bookmarks => vec![false; rows.len()],
        };
        let hovered = self.hovered_place;

        let mut children: Vec<AnyElement> = Vec::with_capacity(rows.len());
        for (index, row) in rows.iter().enumerate() {
            if let Some(heading) = &row.heading {
                children.push(
                    div()
                        .id(("place-heading", index))
                        .pt(px(10.))
                        .pb(px(4.))
                        .px(px(9.))
                        .text_size(px(13.))
                        .text_color(rgb(TEXT_DIM))
                        .child(heading.clone())
                        .into_any_element(),
                );
                continue;
            }

            let url = row.url.clone();
            let mut entry = div()
                .id(("place", index))
                .relative()
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(16.))
                .h(px(40.))
                .px(px(9.))
                .pr(px(30.))
                .hover(|style| style.bg(rgb(HOVER_BG)))
                .on_hover(cx.listener(move |shell, is_hovered: &bool, _window, cx| {
                    let target = if *is_hovered { Some(index) } else { None };
                    if shell.hovered_place != target {
                        shell.hovered_place = target;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener({
                    let url = url.clone();
                    move |shell, _, _window, cx| shell.commit_location(&url, cx)
                }));
            if marked[index] {
                entry = entry.child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(TEXT_DIM))
                        .child("★"),
                );
            }
            entry = entry
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .text_size(px(15.))
                        .child(row.title.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .text_size(px(13.))
                        .text_color(rgb(TEXT_DIM))
                        .child(url.clone()),
                );
            if hovered == Some(index) {
                entry = entry.child(
                    div()
                        .id(("place-delete", index))
                        .absolute()
                        .right(px(6.))
                        .top(px(10.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(20.))
                        .rounded(px(4.))
                        .text_size(px(14.))
                        .text_color(rgb(TEXT_DIM))
                        .hover(|style| style.bg(rgb(0xdedede)))
                        .on_click(cx.listener(move |shell, _, _window, cx| {
                            cx.stop_propagation();
                            shell.remove_place_entry(view, &url, cx);
                        }))
                        .child("×"),
                );
            }
            children.push(entry.into_any_element());
        }

        Some(
            div()
                .absolute()
                .top(px(TITLEBAR_HEIGHT))
                .left_0()
                .right_0()
                .bg(rgb(PAGE_BG))
                .border_b_1()
                .border_color(rgb(BORDER))
                .pt(px(4.))
                .pb(px(8.))
                .pl(px(52.))
                .pr(px(16.))
                .occlude()
                .children(children)
                .into_any_element(),
        )
    }
}

impl Shell {
    /// Min's task overlay (`js/taskOverlay/*`, `css/taskOverlay.css`): full-window
    /// white sheet listing tasks and their tabs, with a delete per task and a
    /// "New Task" sheet button.
    fn task_overlay(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.overlay {
            return None;
        }
        let needle = self.task_query.trim().to_lowercase();
        let renaming = self.renaming;

        let mut sections: Vec<AnyElement> = Vec::new();
        for (task_index, task) in self.tasks.iter().enumerate() {
            let visible_tabs: Vec<(usize, &TabInfo)> = task
                .tabs
                .iter()
                .enumerate()
                .filter(|(_, tab)| {
                    needle.is_empty()
                        || format!("{} {}", tab.url, tab.title)
                            .to_lowercase()
                            .contains(&needle)
                })
                .collect();
            if !needle.is_empty() && visible_tabs.is_empty() {
                continue;
            }
            let chevron = if task.collapsed { "▸" } else { "▾" };
            let date = format_epoch(task.created_at);

            let mut header = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(44.))
                .px(px(12.))
                .child(
                    div()
                        .id(("task-collapse", task_index))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(24.))
                        .rounded(px(5.))
                        .text_size(px(13.))
                        .text_color(rgb(TEXT_DIM))
                        .hover(|style| style.bg(rgb(HOVER_BG)))
                        .on_click(cx.listener(move |shell, _, _window, cx| {
                            shell.toggle_collapse(task_index, cx)
                        }))
                        .child(chevron),
                );
            if renaming == Some(task_index) {
                header = header.child(
                    div().w(px(280.)).h(px(28.)).flex().items_center().child(
                        Input::new(&self.rename_input)
                            .appearance(false)
                            .bordered(false)
                            .with_size(Size::Large),
                    ),
                );
            } else {
                header = header.child(
                    div()
                        .id(("task-name", task_index))
                        .cursor_pointer()
                        .text_size(px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            shell.start_rename(task_index, window, cx)
                        }))
                        .child(task.name.clone()),
                );
            }
            header = header
                .child(div().flex_1())
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(rgb(TEXT_DIM))
                        .child(date),
                )
                .child(
                    div()
                        .id(("task-delete", task_index))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(28.))
                        .rounded(px(6.))
                        .hover(|style| style.bg(rgb(HOVER_BG)))
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            shell.delete_task(task_index, window, cx)
                        }))
                        .child(
                            Icon::new(IconName::Trash)
                                .with_size(Size::Small)
                                .text_color(rgb(TEXT_DIM)),
                        ),
                );

            let task_id = task.id;
            let mut rows: Vec<AnyElement> = Vec::new();
            if !task.collapsed {
                for (tab_index, tab) in visible_tabs {
                    let title = if tab.title.is_empty() {
                        tab.url.clone()
                    } else {
                        tab.title.clone()
                    };
                    let title = if tab.private {
                        format!("⊘ {title}")
                    } else {
                        title
                    };
                    rows.push(
                        div()
                            .id(("task-tab", task_index * 50 + tab_index))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .h(px(40.))
                            .px(px(12.))
                            .rounded(px(5.))
                            .hover(|style| style.bg(rgb(HOVER_BG)))
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                shell.select_task(task_index, window, cx);
                                shell.activate(tab_index, window, cx);
                            }))
                            .on_drag(
                                DraggedTab {
                                    task: task.id,
                                    from: tab_index,
                                    title: title.clone(),
                                },
                                move |dragged: &DraggedTab, _offset, _window, cx| {
                                    let title = dragged.title.clone();
                                    cx.new(|_| DragGhost { title })
                                },
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .overflow_hidden()
                                    .text_size(px(15.))
                                    .child(title),
                            )
                            .child(
                                div().flex_1().flex().justify_end().child(
                                    div()
                                        .overflow_hidden()
                                        .text_size(px(14.))
                                        .text_color(rgb(TEXT_DIM))
                                        .child(tab.url.clone()),
                                ),
                            )
                            .on_drop(cx.listener(
                                move |shell, dragged: &DraggedTab, _window, cx| {
                                    shell.move_tab_across(
                                        dragged.task,
                                        dragged.from,
                                        task_id,
                                        Some(tab_index),
                                        cx,
                                    )
                                },
                            ))
                            .into_any_element(),
                    );
                }
            }

            sections.push(
                div()
                    .flex()
                    .flex_col()
                    .pt(px(6.))
                    .child(header)
                    .children(rows)
                    .on_drop(
                        cx.listener(move |shell, dragged: &DraggedTab, _window, cx| {
                            shell.move_tab_across(dragged.task, dragged.from, task_id, None, cx)
                        }),
                    )
                    .into_any_element(),
            );
        }

        let strip =
            div()
                .relative()
                .flex_none()
                .h(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(450.))
                        .h(px(26.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .rounded(px(4.))
                        .bg(rgb(0xf0f0f0))
                        .px(px(8.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(rgb(TEXT_DIM))
                                .child("⌕"),
                        )
                        .child(
                            Input::new(&self.task_search)
                                .appearance(false)
                                .bordered(false)
                                .with_size(Size::Small),
                        ),
                )
                .child(div().absolute().right(px(8.)).child(
                    icon_button("tasks-close", "≡").text_size(px(18.)).on_click(
                        cx.listener(|shell, _, window, cx| shell.toggle_overlay(window, cx)),
                    ),
                ));

        Some(
            div()
                .id("task-overlay")
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0()
                .bg(rgb(PAGE_BG))
                .flex()
                .flex_col()
                .child(strip)
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .px(px(75.))
                        .flex()
                        .flex_col()
                        .children(sections)
                        .child(
                            div()
                                .id("new-task")
                                .cursor_pointer()
                                .mt(px(16.))
                                .h(px(44.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(6.))
                                .bg(rgb(0xf2f2f2))
                                .hover(|style| style.bg(rgb(0xe9e9e9)))
                                .text_size(px(15.))
                                .on_click(
                                    cx.listener(|shell, _, window, cx| shell.new_task(window, cx)),
                                )
                                .child("New Task"),
                        ),
                )
                .into_any_element(),
        )
    }
}

impl Shell {
    fn palette_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.palette_open {
            return None;
        }
        let matches = palette_matches(&self.palette_query);
        let rows: Vec<AnyElement> = matches
            .into_iter()
            .map(|(command, label, shortcut)| {
                div()
                    .id(label)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(34.))
                    .px(px(10.))
                    .rounded(px(5.))
                    .text_size(px(14.))
                    .hover(|style| style.bg(rgb(HOVER_BG)))
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.run_palette(command, window, cx)
                    }))
                    .child(label)
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(TEXT_DIM))
                            .child(shortcut),
                    )
                    .into_any_element()
            })
            .collect();
        let body = if rows.is_empty() {
            vec![
                div()
                    .h(px(34.))
                    .flex()
                    .items_center()
                    .px(px(10.))
                    .text_size(px(13.))
                    .text_color(rgb(TEXT_DIM))
                    .child("No matching commands")
                    .into_any_element(),
            ]
        } else {
            rows
        };

        Some(
            div()
                .id("palette")
                .absolute()
                .top(px(64.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .w(px(520.))
                        .rounded(px(10.))
                        .bg(rgb(PAGE_BG))
                        .border_1()
                        .border_color(rgb(BORDER))
                        .p(px(8.))
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .occlude()
                        .child(
                            div()
                                .h(px(36.))
                                .flex()
                                .items_center()
                                .rounded(px(6.))
                                .bg(rgb(0xf4f4f4))
                                .px(px(10.))
                                .child(
                                    Input::new(&self.palette_input)
                                        .appearance(false)
                                        .bordered(false)
                                        .with_size(Size::Medium),
                                ),
                        )
                        .children(body),
                )
                .into_any_element(),
        )
    }

    fn settings_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.settings_open {
            return None;
        }
        let record = self.record_history;
        let entries = self.history_entries;
        Some(
            div()
                .id("settings")
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0()
                .bg(rgba(0x00000026))
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .child(
                    div()
                        .w(px(460.))
                        .rounded(px(12.))
                        .bg(rgb(PAGE_BG))
                        .border_1()
                        .border_color(rgb(BORDER))
                        .p(px(20.))
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .child(
                            div()
                                .text_size(px(16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Settings"),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().text_size(px(14.)).child("Record browsing history"))
                                .child(
                                    div()
                                        .id("toggle-history")
                                        .cursor_pointer()
                                        .h(px(26.))
                                        .px(px(12.))
                                        .rounded(px(6.))
                                        .bg(rgb(0xf2f2f2))
                                        .hover(|style| style.bg(rgb(0xe9e9e9)))
                                        .flex()
                                        .items_center()
                                        .text_size(px(13.))
                                        .on_click(cx.listener(|shell, _, _window, cx| {
                                            shell.toggle_record_history(cx)
                                        }))
                                        .child(if record { "On" } else { "Off" }),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(14.))
                                        .text_color(rgb(TEXT_DIM))
                                        .child(format!("History entries: {entries}")),
                                )
                                .child(
                                    div()
                                        .id("clear-history")
                                        .cursor_pointer()
                                        .h(px(26.))
                                        .px(px(12.))
                                        .rounded(px(6.))
                                        .bg(rgb(0xf2f2f2))
                                        .hover(|style| style.bg(rgb(0xe9e9e9)))
                                        .flex()
                                        .items_center()
                                        .text_size(px(13.))
                                        .on_click(cx.listener(|shell, _, _window, cx| {
                                            shell.clear_history(cx)
                                        }))
                                        .child("Clear History"),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(8.))
                                .pt(px(4.))
                                .child(
                                    div()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("Custom bangs"),
                                )
                                .child(
                                    div().text_size(px(12.)).text_color(rgb(TEXT_DIM)).child(
                                        "Type !phrase and a URL; %s becomes the search text.",
                                    ),
                                )
                                .children(self.custom_bangs.iter().take(8).enumerate().map(
                                    |(index, bang)| {
                                        let phrase = bang.phrase.clone();
                                        div()
                                            .id(("custom-bang", index))
                                            .flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .h(px(24.))
                                            .child(
                                                div()
                                                    .w(px(96.))
                                                    .overflow_hidden()
                                                    .text_size(px(13.))
                                                    .child(format!("!{}", bang.phrase)),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .overflow_hidden()
                                                    .text_size(px(12.))
                                                    .text_color(rgb(TEXT_DIM))
                                                    .child(bang.redirect.clone()),
                                            )
                                            .child(
                                                div()
                                                    .id(("custom-bang-remove", index))
                                                    .cursor_pointer()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .size(px(20.))
                                                    .rounded(px(4.))
                                                    .text_size(px(13.))
                                                    .text_color(rgb(TEXT_DIM))
                                                    .hover(|style| style.bg(rgb(0xe9e9e9)))
                                                    .on_click(cx.listener(
                                                        move |shell, _, _window, cx| {
                                                            shell.remove_custom_bang(&phrase, cx)
                                                        },
                                                    ))
                                                    .child("×"),
                                            )
                                            .into_any_element()
                                    },
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(
                                            div()
                                                .flex_1()
                                                .h(px(30.))
                                                .flex()
                                                .items_center()
                                                .rounded(px(6.))
                                                .bg(rgb(0xf4f4f4))
                                                .px(px(8.))
                                                .child(
                                                    Input::new(&self.bang_input)
                                                        .appearance(false)
                                                        .bordered(false)
                                                        .with_size(Size::Small),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id("add-bang")
                                                .cursor_pointer()
                                                .h(px(28.))
                                                .px(px(12.))
                                                .rounded(px(6.))
                                                .bg(rgb(0xf2f2f2))
                                                .hover(|style| style.bg(rgb(0xe9e9e9)))
                                                .flex()
                                                .items_center()
                                                .text_size(px(13.))
                                                .on_click(cx.listener(|shell, _, window, cx| {
                                                    shell.add_custom_bang(window, cx)
                                                }))
                                                .child("Add"),
                                        ),
                                ),
                        )
                        .child(
                            div().flex().justify_end().child(
                                div()
                                    .id("settings-done")
                                    .cursor_pointer()
                                    .h(px(28.))
                                    .px(px(16.))
                                    .rounded(px(6.))
                                    .bg(rgb(0xf2f2f2))
                                    .hover(|style| style.bg(rgb(0xe9e9e9)))
                                    .flex()
                                    .items_center()
                                    .text_size(px(13.))
                                    .on_click(
                                        cx.listener(|shell, _, _window, cx| {
                                            shell.close_settings(cx)
                                        }),
                                    )
                                    .child("Done"),
                            ),
                        ),
                )
                .into_any_element(),
        )
    }

    fn menu_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.menu_open {
            return None;
        }
        let focus_check = if self.focus_mode { "✓" } else { "" };
        let bookmarked = self
            .storage
            .as_ref()
            .and_then(|storage| storage.is_bookmarked(&self.active_tab().url).ok())
            .unwrap_or(false);
        let bookmark_label = if bookmarked {
            "Remove Bookmark"
        } else {
            "Bookmark This Page"
        };
        let rows: Vec<AnyElement> = vec![
            menu_row("menu-new-tab", "New Tab", "⌘T")
                .on_click(cx.listener(|shell, _, window, cx| {
                    shell.menu_open = false;
                    shell.new_tab(window, cx);
                }))
                .into_any_element(),
            menu_row("menu-new-private-tab", "New Private Tab", "⇧⌘P")
                .on_click(cx.listener(|shell, _, window, cx| {
                    shell.menu_open = false;
                    shell.new_private_tab(window, cx);
                }))
                .into_any_element(),
            menu_row("menu-new-task", "New Task", "⌘N")
                .on_click(cx.listener(|shell, _, window, cx| {
                    shell.menu_open = false;
                    shell.new_task(window, cx);
                }))
                .into_any_element(),
            menu_row("menu-reload", "Reload", "⌘R")
                .on_click(cx.listener(|shell, _, _window, cx| {
                    shell.menu_open = false;
                    shell.reload(cx);
                }))
                .into_any_element(),
            menu_row("menu-bookmark", bookmark_label, "⌘D")
                .on_click(cx.listener(|shell, _, _window, cx| {
                    shell.menu_open = false;
                    shell.toggle_bookmark(cx);
                }))
                .into_any_element(),
            menu_row("menu-palette", "Command Palette", "⌘E")
                .on_click(cx.listener(|shell, _, window, cx| {
                    shell.menu_open = false;
                    shell.open_palette(window, cx);
                }))
                .into_any_element(),
            menu_row("menu-settings", "Settings…", "⌘,")
                .on_click(cx.listener(|shell, _, _window, cx| {
                    shell.menu_open = false;
                    shell.open_settings(cx);
                }))
                .into_any_element(),
            menu_row("menu-focus", "Focus Mode", focus_check)
                .on_click(cx.listener(|shell, _, _window, cx| {
                    let enabled = !shell.focus_mode;
                    shell.set_focus_mode(enabled, cx);
                }))
                .into_any_element(),
            menu_row("menu-quit", "Quit Min-Next", "⌘Q")
                .on_click(cx.listener(|shell, _, _window, cx| {
                    shell.menu_open = false;
                    cx.quit();
                }))
                .into_any_element(),
        ];

        Some(
            div()
                .id("menu-panel")
                .absolute()
                .top(px(TITLEBAR_HEIGHT))
                .right(px(4.))
                .w(px(236.))
                .px(px(4.))
                .py(px(4.))
                .rounded(px(8.))
                .bg(rgb(PAGE_BG))
                .border_1()
                .border_color(rgb(BORDER))
                .occlude()
                .children(rows)
                .into_any_element(),
        )
    }

    fn focus_warning_modal(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.focus_warning {
            return None;
        }
        Some(
            div()
                .id("focus-warning")
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0()
                .bg(rgba(0x00000026))
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .child(
                    div()
                        .w(px(380.))
                        .rounded(px(12.))
                        .bg(rgb(PAGE_BG))
                        .border_1()
                        .border_color(rgb(BORDER))
                        .p(px(20.))
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Focus Mode is on"),
                        )
                        .child(
                            div().text_size(px(14.)).text_color(rgb(TEXT_DIM)).child(
                                "Exit Focus Mode from the menu to open tabs or switch tasks.",
                            ),
                        )
                        .child(
                            div()
                                .id("focus-ok")
                                .cursor_pointer()
                                .mt(px(4.))
                                .h(px(32.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(6.))
                                .bg(rgb(0xf2f2f2))
                                .hover(|style| style.bg(rgb(0xe9e9e9)))
                                .text_size(px(14.))
                                .on_click(cx.listener(|shell, _, _window, cx| {
                                    shell.focus_warning = false;
                                    cx.notify();
                                }))
                                .child("OK"),
                        ),
                )
                .into_any_element(),
        )
    }
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let overlay = self.search_overlay(cx);
        let titlebar = self.titlebar(cx);

        div()
            .id("root")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(PAGE_BG))
            .text_color(rgb(TEXT))
            .on_action(cx.listener(|shell, _: &NewTab, window, cx| shell.new_tab(window, cx)))
            .on_action(cx.listener(|shell, _: &CloseTab, window, cx| {
                let index = shell.active_index();
                shell.close_tab(index, window, cx)
            }))
            .on_action(
                cx.listener(|shell, _: &FocusLocation, window, cx| {
                    shell.focus_location(window, cx)
                }),
            )
            .on_action(
                cx.listener(|shell, _: &StopOrDismiss, _window, cx| shell.stop_or_dismiss(cx)),
            )
            .on_action(cx.listener(|shell, _: &GoBack, _window, cx| shell.go_back(cx)))
            .on_action(cx.listener(|shell, _: &GoForward, _window, cx| shell.go_forward(cx)))
            .on_action(cx.listener(|shell, _: &ReloadPage, _window, cx| shell.reload(cx)))
            .on_action(cx.listener(|shell, _: &NextTab, window, cx| shell.next_tab(window, cx)))
            .on_action(cx.listener(|shell, _: &PrevTab, window, cx| shell.prev_tab(window, cx)))
            .on_action(
                cx.listener(|shell, _: &RestoreTab, window, cx| shell.restore_tab(window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectFirstTab, window, cx| shell.select_first(window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectLastTab, window, cx| shell.select_last(window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectTab1, window, cx| shell.activate(0, window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectTab2, window, cx| shell.activate(1, window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectTab3, window, cx| shell.activate(2, window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectTab4, window, cx| shell.activate(3, window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectTab5, window, cx| shell.activate(4, window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectTab6, window, cx| shell.activate(5, window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectTab7, window, cx| shell.activate(6, window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectTab8, window, cx| shell.activate(7, window, cx)),
            )
            .on_action(cx.listener(|shell, _: &MoveTabLeft, _window, cx| shell.move_tab_left(cx)))
            .on_action(cx.listener(|shell, _: &MoveTabRight, _window, cx| shell.move_tab_right(cx)))
            .on_action(cx.listener(|shell, _: &NewTask, window, cx| shell.new_task(window, cx)))
            .on_action(
                cx.listener(|shell, _: &NewPrivateTab, window, cx| {
                    shell.new_private_tab(window, cx)
                }),
            )
            .on_action(
                cx.listener(|shell, _: &ToggleTasks, window, cx| shell.toggle_overlay(window, cx)),
            )
            .on_action(cx.listener(|shell, _: &NextTask, window, cx| shell.next_task(window, cx)))
            .on_action(cx.listener(|shell, _: &PrevTask, window, cx| shell.prev_task(window, cx)))
            .on_action(
                cx.listener(|shell, _: &ToggleBookmark, _window, cx| shell.toggle_bookmark(cx)),
            )
            .on_action(cx.listener(|shell, _: &ShowBookmarks, window, cx| {
                shell.open_place_view(PlaceView::Bookmarks, window, cx)
            }))
            .on_action(cx.listener(|shell, _: &ShowHistory, window, cx| {
                shell.open_place_view(PlaceView::History, window, cx)
            }))
            .on_action(cx.listener(|shell, _: &FindInPage, window, cx| shell.open_find(window, cx)))
            .child(titlebar)
            .child(div().flex_1().flex().items_center().justify_center().child(
                div().text_size(px(12.)).text_color(rgb(0xc7c9cc)).child(
                    if ENGINE_NAME == "mock" {
                        "mock engine · build with --features cef for web content"
                    } else {
                        ""
                    },
                ),
            ))
            .children(self.task_overlay(cx))
            .children(self.find_bar(cx))
            .children(
                if self.mode == Mode::Search && !self.overlay && !self.menu_open {
                    Some(
                        div()
                            .id("edit-mode-catcher")
                            .absolute()
                            .top(px(CHROME_HEIGHT))
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .on_click(
                                cx.listener(|shell, _, _window, cx| shell.dismiss_search(cx)),
                            ),
                    )
                } else {
                    None
                },
            )
            .children(overlay)
            .children(self.menu_panel(cx))
            .children(self.palette_panel(cx))
            .children(self.settings_panel(cx))
            .children(self.focus_warning_modal(cx))
    }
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
        CefEngine::new(cef_cache_dir()).helper_process();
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
    gpui_kit::application().run(move |cx: &mut App| {
        gpui_kit::init(cx);
        cx.set_menus(build_menus(false));
        // Mirrors js/util/keyMap.js in Min Browser (revision ef39979).
        cx.bind_keys([
            KeyBinding::new("cmd-t", NewTab, None),
            KeyBinding::new("cmd-w", CloseTab, None),
            KeyBinding::new("cmd-l", FocusLocation, None),
            KeyBinding::new("cmd-k", FocusLocation, None),
            KeyBinding::new("cmd-r", ReloadPage, None),
            KeyBinding::new("f5", ReloadPage, None),
            KeyBinding::new("escape", StopOrDismiss, None),
            KeyBinding::new("cmd-left", GoBack, None),
            KeyBinding::new("cmd-right", GoForward, None),
            KeyBinding::new("ctrl-tab", NextTab, None),
            KeyBinding::new("alt-cmd-right", NextTab, None),
            KeyBinding::new("shift-cmd-]", NextTab, None),
            KeyBinding::new("shift-cmd-pagedown", NextTab, None),
            KeyBinding::new("ctrl-shift-tab", PrevTab, None),
            KeyBinding::new("alt-cmd-left", PrevTab, None),
            KeyBinding::new("shift-cmd-[", PrevTab, None),
            KeyBinding::new("shift-cmd-pageup", PrevTab, None),
            KeyBinding::new("shift-cmd-t", RestoreTab, None),
            KeyBinding::new("shift-cmd-9", SelectFirstTab, None),
            KeyBinding::new("cmd-9", SelectLastTab, None),
            KeyBinding::new("cmd-1", SelectTab1, None),
            KeyBinding::new("cmd-2", SelectTab2, None),
            KeyBinding::new("cmd-3", SelectTab3, None),
            KeyBinding::new("cmd-4", SelectTab4, None),
            KeyBinding::new("cmd-5", SelectTab5, None),
            KeyBinding::new("cmd-6", SelectTab6, None),
            KeyBinding::new("cmd-7", SelectTab7, None),
            KeyBinding::new("cmd-8", SelectTab8, None),
            KeyBinding::new("alt-cmd-shift-left", MoveTabLeft, None),
            KeyBinding::new("alt-cmd-shift-right", MoveTabRight, None),
            KeyBinding::new("cmd-d", ToggleBookmark, None),
            KeyBinding::new("shift-cmd-b", ShowBookmarks, None),
            KeyBinding::new("shift-cmd-h", ShowHistory, None),
            KeyBinding::new("cmd-f", FindInPage, None),
            KeyBinding::new("shift-cmd-p", NewPrivateTab, None),
            KeyBinding::new("cmd-e", OpenPalette, None),
            KeyBinding::new("cmd-,", OpenSettings, None),
            KeyBinding::new("cmd-q", QuitApp, None),
            KeyBinding::new("shift-cmd-f", ToggleFocusMode, None),
            KeyBinding::new("cmd-n", NewTask, None),
            KeyBinding::new("shift-cmd-e", ToggleTasks, None),
            KeyBinding::new("cmd-]", NextTask, None),
            KeyBinding::new("cmd-[", PrevTask, None),
        ]);

        let commands = run_commands.clone();
        let (window, entity) = open_window(window_options(cx), cx, move |window, cx| {
            cx.new(|cx| Shell::new(window, cx, commands.clone(), storage, workspace))
        })
        .expect("failed to open GPUI window");
        cx.activate(true);

        let task_engine = run_engine.clone();
        let task_commands = run_commands.clone();
        cx.spawn(async move |cx| {
            let mut active_tab: Option<TabId> = None;
            let mut attached = false;
            let mut urls: std::collections::BTreeMap<TabId, String> =
                std::collections::BTreeMap::new();

            let mut tick: u32 = 0;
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
                // Give focus back to the page once the find bar closes (Min's
                // `findinpage.end()` refocuses the web view).
                let blur_find =
                    entity.update(cx, |shell, _cx| shell.find_focused && !shell.find_open);
                if blur_find {
                    let _ = window.update(cx, |_view, window, cx| window.blur(cx));
                    entity.update(cx, |shell, _cx| shell.find_focused = false);
                }
                task_engine.borrow_mut().pump();

                let queued: Vec<Command> = {
                    let mut queue = task_commands.borrow_mut();
                    std::mem::take(&mut *queue)
                };
                for command in queued {
                    match command {
                        Command::Activate { tab } => {
                            if let Some(previous) = active_tab {
                                if previous != tab {
                                    let _ = task_engine.borrow_mut().close_browser(previous);
                                }
                            }
                            active_tab = Some(tab);
                            attached = false;
                        }
                        Command::Navigate { tab, url } => {
                            urls.insert(tab, url.clone());
                            if active_tab == Some(tab) && attached {
                                if let Err(error) = task_engine.borrow_mut().navigate(tab, &url) {
                                    warn!("navigation failed: {error}");
                                }
                            }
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
                        Command::Close { tab } => {
                            let _ = task_engine.borrow_mut().close_browser(tab);
                            urls.remove(&tab);
                            if active_tab == Some(tab) {
                                active_tab = None;
                                attached = false;
                            }
                        }
                    }
                }

                if let Some(tab) = active_tab {
                    if !attached && task_engine.borrow().is_ready() {
                        let placement = window
                            .update(cx, |_view, window, _| view_placement(window))
                            .ok()
                            .flatten();
                        if let Some((parent, bounds)) = placement {
                            let private = entity.update(cx, |shell, _cx| shell.tab_is_private(tab));
                            let result = task_engine
                                .borrow_mut()
                                .create_browser(tab, parent, bounds, private);
                            match result {
                                Ok(()) => {
                                    attached = true;
                                    let url = urls
                                        .get(&tab)
                                        .cloned()
                                        .unwrap_or_else(|| HOME_URL.to_string());
                                    info!("tab {tab}: view attached; navigating to {url}");
                                    if let Err(error) = task_engine.borrow_mut().navigate(tab, &url)
                                    {
                                        warn!("navigation failed: {error}");
                                    }
                                }
                                Err(BrowserError::NotInitialized) => {}
                                Err(error) => {
                                    warn!("tab {tab}: browser creation failed: {error}");
                                    attached = true;
                                }
                            }
                        }
                    }
                }

                let events = task_engine.borrow_mut().take_events();
                if !events.is_empty() {
                    for event in &events {
                        tracing::debug!("browser event: {event:?}");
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
