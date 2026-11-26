#[cfg(all(feature = "cef", target_os = "macos"))]
use browser_engine::CefEngine;
#[cfg(not(all(feature = "cef", target_os = "macos")))]
use browser_engine::MockBrowserEngine;
use browser_engine::{BrowserEngine, BrowserError, BrowserEvent, ParentView, TabId, ViewRect};
use gpui_kit::component::input::{Input, InputEvent, InputState};
#[cfg(target_os = "macos")]
use gpui_kit::point;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Context, Entity, Render, Subscription, TitlebarOptions, Window, WindowBounds,
    WindowControlArea, WindowOptions, div, open_window, px, rgb, size,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

#[cfg(all(feature = "cef", target_os = "macos"))]
mod appkit;

/// Min-style tab band. macOS traffic lights live inside it.
const TABBAND_HEIGHT: f32 = 34.;
/// Address/search row below the tab band.
const TOOLBAR_HEIGHT: f32 = 36.;
/// Total native chrome height; the web view starts below it.
const CHROME_HEIGHT: f32 = TABBAND_HEIGHT + TOOLBAR_HEIGHT;

#[cfg(target_os = "macos")]
const TABBAND_LEFT_INSET: f32 = 84.;
#[cfg(not(target_os = "macos"))]
const TABBAND_LEFT_INSET: f32 = 12.;

const HOME_URL: &str = "https://example.com/";

const ENGINE_NAME: &str = if cfg!(all(feature = "cef", target_os = "macos")) {
    "CEF"
} else {
    "mock"
};

const BG: u32 = 0x171719;
const CHROME_BG: u32 = 0x1d1d20;
const SURFACE: u32 = 0x28282c;
const SURFACE_ACTIVE: u32 = 0x333338;
const BORDER: u32 = 0x343438;
const TEXT: u32 = 0xe7e7e9;
const TEXT_DIM: u32 = 0x9a9aa2;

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
        // 34 px band: (34 - 14) / 2 = 10 keeps the buttons centered.
        traffic_light_position: Some(point(px(14.), px(10.))),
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

#[cfg(all(feature = "cef", target_os = "macos"))]
fn cef_cache_dir() -> std::path::PathBuf {
    match std::env::var_os("HOME") {
        Some(home) => {
            std::path::PathBuf::from(home).join("Library/Application Support/Min-Next/cef")
        }
        None => std::env::temp_dir().join("min-next-cef"),
    }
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
    Activate { tab: TabId },
    Navigate { tab: TabId, url: String },
    Close { tab: TabId },
}

struct TabInfo {
    id: TabId,
    title: String,
    url: String,
    is_loading: bool,
}

impl TabInfo {
    fn new(id: TabId, url: &str) -> Self {
        Self {
            id,
            title: "New Tab".into(),
            url: url.into(),
            is_loading: false,
        }
    }
}

struct Shell {
    tabs: Vec<TabInfo>,
    active: usize,
    next_tab_id: TabId,
    input: Entity<InputState>,
    commands: Rc<RefCell<Vec<Command>>>,
    _input_subscription: Subscription,
}

impl Shell {
    fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        commands: Rc<RefCell<Vec<Command>>>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search or enter address"));
        let subscription = cx.subscribe(&input, |shell, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                shell.submit(cx);
            }
        });
        input.update(cx, |state, cx| state.focus(window, cx));

        commands.borrow_mut().push(Command::Activate { tab: 1 });
        commands.borrow_mut().push(Command::Navigate {
            tab: 1,
            url: HOME_URL.into(),
        });

        Self {
            tabs: vec![TabInfo::new(1, HOME_URL)],
            active: 0,
            next_tab_id: 2,
            input,
            commands,
            _input_subscription: subscription,
        }
    }

    fn active_tab(&self) -> &TabInfo {
        &self.tabs[self.active]
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        let url = normalize_location(&text);
        let tab = self.active_tab().id;
        let tab_info = &mut self.tabs[self.active];
        tab_info.url = url.clone();
        tab_info.is_loading = true;
        self.commands
            .borrow_mut()
            .push(Command::Navigate { tab, url });
        cx.notify();
    }

    fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(TabInfo::new(id, HOME_URL));
        self.active = self.tabs.len() - 1;
        self.commands
            .borrow_mut()
            .push(Command::Activate { tab: id });
        self.commands.borrow_mut().push(Command::Navigate {
            tab: id,
            url: HOME_URL.into(),
        });
        self.input
            .update(cx, |state, cx| state.set_value(HOME_URL, window, cx));
        cx.notify();
    }

    fn activate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index == self.active || index >= self.tabs.len() {
            return;
        }
        self.active = index;
        let tab = self.active_tab().id;
        self.commands.borrow_mut().push(Command::Activate { tab });
        let url = self.active_tab().url.clone();
        self.input
            .update(cx, |state, cx| state.set_value(url, window, cx));
        cx.notify();
    }

    fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(index).id;
        self.commands.borrow_mut().push(Command::Close { tab });
        if self.tabs.is_empty() {
            self.new_tab(window, cx);
            return;
        }
        if index <= self.active {
            self.active = self.active.saturating_sub(1);
        }
        let active = self.active_tab().id;
        self.commands
            .borrow_mut()
            .push(Command::Activate { tab: active });
        let url = self.active_tab().url.clone();
        self.input
            .update(cx, |state, cx| state.set_value(url, window, cx));
        cx.notify();
    }

    fn apply(&mut self, event: BrowserEvent) {
        let (tab_id, state) = match event {
            BrowserEvent::NavigationChanged { tab_id, state } => (tab_id, Some(state)),
            BrowserEvent::LoadFinished { tab_id } => (tab_id, None),
            BrowserEvent::LoadFailed { .. } => return,
        };
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == tab_id) else {
            return;
        };
        if let Some(state) = state {
            if !state.url.is_empty() {
                tab.url = state.url;
            }
            if !state.title.is_empty() {
                tab.title = state.title;
            }
            tab.is_loading = state.is_loading;
        } else {
            tab.is_loading = false;
        }
    }
}

fn normalize_location(input: &str) -> String {
    let text = input.trim();
    if text.is_empty() {
        return "about:blank".into();
    }
    if text.contains("://") || text.starts_with("about:") {
        return text.into();
    }
    let looks_like_host = !text.contains(char::is_whitespace) && text.contains('.');
    if looks_like_host {
        return format!("https://{text}");
    }
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char)
            }
            b' ' => encoded.push('+'),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    format!("https://duckduckgo.com/?q={encoded}")
}

fn tab_button(label: String, active: bool) -> impl IntoElement {
    div()
        .id(label.clone())
        .flex()
        .items_center()
        .gap(px(6.))
        .h(px(26.))
        .max_w(px(200.))
        .px(px(10.))
        .rounded(px(7.))
        .bg(rgb(if active { SURFACE_ACTIVE } else { SURFACE }))
        .text_color(rgb(if active { TEXT } else { TEXT_DIM }))
        .text_size(px(12.))
        .child(div().overflow_hidden().child(label))
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.active;
        let tab_strip = self
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let label = if tab.title.is_empty() {
                    tab.url.clone()
                } else if tab.is_loading {
                    format!("{}…", tab.title)
                } else {
                    tab.title.clone()
                };
                div()
                    .id(("tab", index))
                    .cursor_pointer()
                    .on_click(
                        cx.listener(move |shell, _, window, cx| shell.activate(index, window, cx)),
                    )
                    .child(tab_button(label, index == active))
            })
            .collect::<Vec<_>>();

        let close_buttons = self
            .tabs
            .iter()
            .enumerate()
            .map(|(index, _)| {
                div()
                    .id(("close", index))
                    .cursor_pointer()
                    .text_color(rgb(TEXT_DIM))
                    .text_size(px(12.))
                    .on_click(
                        cx.listener(move |shell, _, window, cx| shell.close_tab(index, window, cx)),
                    )
                    .child("×")
            })
            .collect::<Vec<_>>();

        let tabs_row = tab_strip.into_iter().zip(close_buttons).fold(
            div().flex().items_center().gap(px(6.)),
            |row, (tab, close)| {
                row.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .child(tab)
                        .child(close),
                )
            },
        );

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .child(
                div()
                    .flex_none()
                    .h(px(TABBAND_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .pl(px(TABBAND_LEFT_INSET))
                    .pr(px(10.))
                    .bg(rgb(CHROME_BG))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .window_control_area(WindowControlArea::Drag)
                    .child(tabs_row)
                    .child({
                        div()
                            .id("new-tab")
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(22.))
                            .rounded(px(6.))
                            .bg(rgb(SURFACE))
                            .text_color(rgb(TEXT_DIM))
                            .on_click(cx.listener(|shell, _, window, cx| shell.new_tab(window, cx)))
                            .child("+")
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .h(px(TOOLBAR_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(CHROME_BG))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .w(px(620.))
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .rounded(px(9.))
                            .bg(rgb(SURFACE))
                            .px(px(10.))
                            .child(Input::new(&self.input).appearance(false).bordered(false)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .max_w(px(560.))
                            .text_color(rgb(TEXT_DIM))
                            .child(div().text_size(px(18.)).child(format!(
                                "Min-Next · engine: {ENGINE_NAME}"
                            )))
                            .child(div().child(
                                "Web content is rendered by the engine below this chrome when CEF is enabled.",
                            )),
                    ),
            )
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

    let engine = Rc::new(RefCell::new(engine));
    let commands: Rc<RefCell<Vec<Command>>> = Rc::new(RefCell::new(Vec::new()));

    let run_engine = engine.clone();
    let run_commands = commands.clone();
    gpui_kit::application().run(move |cx: &mut App| {
        gpui_kit::init(cx);
        let commands = run_commands.clone();
        let (window, entity) = open_window(window_options(cx), cx, move |window, cx| {
            cx.new(|cx| Shell::new(window, cx, commands.clone()))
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

            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(8))
                    .await;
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
                            let is_active = active_tab == Some(tab);
                            if is_active && attached {
                                if let Err(error) = task_engine.borrow_mut().navigate(tab, &url) {
                                    warn!("navigation failed: {error}");
                                }
                            }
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
                            let result =
                                task_engine.borrow_mut().create_browser(tab, parent, bounds);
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
