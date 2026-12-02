//! CEF backend (macOS, behind the `cef` feature).
//!
//! Design constraints proven by the 2026-11-26 spike:
//! - CEF must run with `external_message_pump`; the host owns NSApplication and
//!   calls `pump()` on the main thread.
//! - The browser is an NSView subview (`WindowInfo::set_as_child`) of the host
//!   window's view; rects use that view's (bottom-left) coordinate space.
//! - macOS requires an app bundle with `<name> Helper*.app` bundles; helper
//!   processes exit from `initialize()` after `execute_process`.
//! - Views stay alive per tab; switching hides and shows the NSView, it does
//!   not recreate the browser.

mod handlers;
mod password_channel;
mod platform_view;

use crate::pump::fallback_interval_ms;
use crate::{
    BrowserEngine, BrowserError, BrowserEvent, NavigationState, ParentView, TabId, ViewRect,
};
use cef::args::Args;
use cef::wrapper::message_router::MessageRouterBrowserSideHandlerCallbacks;
use cef::*;
use handlers::{
    CefContextMenuHandler, CefDisplayHandler, CefDownloadHandler, CefFindHandler, CefFocusHandler,
    CefKeyboardHandler, CefLifeSpanHandler, CefLoadHandler, CefRequestHandler,
};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::ptr;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::{Duration, Instant};

static CONTEXT_READY: AtomicBool = AtomicBool::new(false);

/// Monotonic clock shared with CEF's message-pump scheduler.
static PUMP_EPOCH: OnceLock<Instant> = OnceLock::new();
/// Absolute pump deadline in ms since `PUMP_EPOCH`; -1 means nothing queued.
static PUMP_DUE_MS: AtomicI64 = AtomicI64::new(-1);
/// Last unconditional pump, used when CEF does not report a schedule.
static LAST_FALLBACK_MS: AtomicI64 = AtomicI64::new(-1000);
/// Last `OnScheduleMessagePumpWork`; negative until CEF calls it once.
static LAST_SCHEDULE_MS: AtomicI64 = AtomicI64::new(-1);

fn now_ms() -> i64 {
    PUMP_EPOCH.get_or_init(Instant::now).elapsed().as_millis() as i64
}

/// CEF tells the host when it next needs `DoMessageLoopWork`; a negative delay
/// means "as soon as possible" and replaces any pending deadline.
fn schedule_pump(delay_ms: i64) {
    let now = now_ms();
    LAST_SCHEDULE_MS.store(now, Ordering::Relaxed);
    let due = if delay_ms <= 0 { 0 } else { now + delay_ms };
    tracing::trace!("cef: schedule pump delay={delay_ms} due={due}");
    let mut current = PUMP_DUE_MS.load(Ordering::SeqCst);
    loop {
        let merged = crate::pump::merge_due(current, due);
        if merged == current {
            break;
        }
        match PUMP_DUE_MS.compare_exchange(current, merged, Ordering::SeqCst, Ordering::SeqCst) {
            Ok(_) => break,
            Err(actual) => current = actual,
        }
    }
}

thread_local! {
    static QUEUE: RefCell<Vec<BrowserEvent>> = const { RefCell::new(Vec::new()) };
    static STATES: RefCell<BTreeMap<TabId, NavigationState>> = const { RefCell::new(BTreeMap::new()) };
    static BROWSERS: RefCell<BTreeMap<TabId, Browser>> = const { RefCell::new(BTreeMap::new()) };
}

pub(super) fn push_event(event: BrowserEvent) {
    QUEUE.with(|queue| queue.borrow_mut().push(event));
}

pub(super) fn tab_for(browser: &mut Browser) -> Option<TabId> {
    let id = browser.identifier();
    BROWSERS.with(|browsers| {
        browsers
            .borrow()
            .iter()
            .find_map(|(tab, known)| (known.identifier() == id).then_some(*tab))
    })
}

fn update_state(tab_id: TabId, update: impl FnOnce(&mut NavigationState)) {
    let state = STATES.with(|states| {
        let mut states = states.borrow_mut();
        let state = states.entry(tab_id).or_default();
        update(state);
        state.clone()
    });
    push_event(BrowserEvent::NavigationChanged { tab_id, state });
}

wrap_app! {
    struct CefProcessApp;
    impl App {
        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(CefBrowserProcessHandler::new())
        }

        fn render_process_handler(&self) -> Option<RenderProcessHandler> {
            Some(password_channel::CefRenderProcessHandler::new())
        }
    }
}

wrap_browser_process_handler! {
    struct CefBrowserProcessHandler;
    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            CONTEXT_READY.store(true, Ordering::SeqCst);
            schedule_pump(0);
        }

        fn on_schedule_message_pump_work(&self, delay_ms: i64) {
            schedule_pump(delay_ms);
        }
    }
}

wrap_client! {
    struct CefClientImpl {
        download_dir: PathBuf,
    }
    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(CefLifeSpanHandler::new())
        }

        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(CefDownloadHandler::new(self.download_dir.clone()))
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(CefRequestHandler::new())
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(CefLoadHandler::new())
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(CefDisplayHandler::new())
        }

        fn find_handler(&self) -> Option<FindHandler> {
            Some(CefFindHandler::new())
        }

        fn keyboard_handler(&self) -> Option<KeyboardHandler> {
            Some(CefKeyboardHandler::new())
        }

        fn focus_handler(&self) -> Option<FocusHandler> {
            Some(CefFocusHandler::new())
        }

        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(CefContextMenuHandler::new())
        }

        fn on_process_message_received(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> i32 {
            i32::from(password_channel::browser_router().on_process_message_received(
                browser.as_deref().cloned(),
                frame.as_deref().cloned(),
                source_process,
                message.as_deref().cloned(),
            ))
        }
    }
}

pub struct CefEngine {
    cache_dir: PathBuf,
    /// CEF retains the app, but keeping our wrapper alive avoids any
    /// release-only lifetime surprises with the process handler.
    _app: Option<App>,
    download_dir: PathBuf,
    started: bool,
    /// One in-memory request context per private tab, so two private tabs
    /// never share cookies or storage.
    private_contexts: BTreeMap<TabId, RequestContext>,
    _loader: Option<library_loader::LibraryLoader>,
}

impl CefEngine {
    pub fn new(cache_dir: PathBuf, download_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            download_dir,
            _app: None,
            started: false,
            private_contexts: BTreeMap::new(),
            _loader: None,
        }
    }

    /// Runs the CEF helper child process. Never returns.
    pub fn helper_process(&mut self) -> ! {
        let args = Args::new();
        // The Chromium sandbox must be initialized before libcef is loaded.
        let mut sandbox = cef::sandbox::Sandbox::new();
        sandbox.initialize(args.as_main_args());
        if let Err(error) = self.load_framework() {
            eprintln!("cef helper: {error}");
            std::process::exit(1);
        }
        let mut app = CefProcessApp::new();
        execute_process(Some(args.as_main_args()), Some(&mut app), ptr::null_mut());
        let _ = &sandbox;
        std::process::exit(0)
    }

    /// Loads libcef and picks the CEF API version. Must run before the host
    /// patches NSApplication for CEF (libcef registers the Cr* protocols itself).
    pub fn load_framework(&mut self) -> Result<(), BrowserError> {
        if self._loader.is_none() {
            let exe = std::env::current_exe()
                .map_err(|error| BrowserError::Startup(error.to_string()))?;
            let helper = std::env::args().any(|arg| arg.starts_with("--type="));
            let loader = library_loader::LibraryLoader::new(&exe, helper);
            if !loader.load() {
                return Err(BrowserError::Startup(
                    "failed to load the CEF framework".into(),
                ));
            }
            self._loader = Some(loader);
            let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
            tracing::info!("cef: framework loaded");
        }
        Ok(())
    }

    fn with_browser<R>(tab_id: TabId, with: impl FnOnce(&Browser) -> R) -> Result<R, BrowserError> {
        BROWSERS.with(|browsers| {
            let browsers = browsers.borrow();
            let browser = browsers
                .get(&tab_id)
                .ok_or(BrowserError::UnknownTab(tab_id))?;
            Ok(with(browser))
        })
    }

    fn view_handle(&self, tab_id: TabId) -> Result<*mut std::ffi::c_void, BrowserError> {
        Self::with_browser(tab_id, |browser| {
            browser
                .host()
                .map(|host| host.window_handle())
                .unwrap_or(ptr::null_mut())
        })
    }
}

impl BrowserEngine for CefEngine {
    fn initialize(&mut self) -> Result<(), BrowserError> {
        if self.started {
            return Ok(());
        }

        self.load_framework()?;
        let args = Args::new();
        let cmd_line = args
            .as_cmd_line()
            .ok_or_else(|| BrowserError::Startup("cannot read command line".into()))?;
        std::fs::create_dir_all(&self.cache_dir)
            .map_err(|error| BrowserError::Startup(error.to_string()))?;
        let cache = CefString::from(
            self.cache_dir
                .to_str()
                .ok_or_else(|| BrowserError::Startup("cache path is not UTF-8".into()))?,
        );

        let main_args = args.as_main_args();
        let mut app = CefProcessApp::new();
        tracing::info!("cef: calling execute_process (browser process)");
        let ret = execute_process(Some(main_args), Some(&mut app), ptr::null_mut());
        if ret != -1 {
            return Err(BrowserError::Startup(format!(
                "execute_process returned {ret} in the browser process"
            )));
        }

        let settings = Settings {
            external_message_pump: 1,
            root_cache_path: cache.clone(),
            cache_path: cache,
            ..Default::default()
        };
        tracing::info!("cef: calling initialize");
        if initialize(
            Some(main_args),
            Some(&settings),
            Some(&mut app),
            ptr::null_mut(),
        ) != 1
        {
            return Err(BrowserError::Startup("cef initialize failed".into()));
        }

        tracing::info!("cef: initialize returned");
        self._app = Some(app);
        self.started = true;
        schedule_pump(0);
        let _ = cmd_line;
        Ok(())
    }

    fn shutdown(&mut self) {
        if !self.started {
            return;
        }
        let tabs: Vec<TabId> =
            BROWSERS.with(|browsers| browsers.borrow().keys().copied().collect());
        for tab_id in tabs {
            let _ = self.close_browser(tab_id);
        }
        for _ in 0..50 {
            do_message_loop_work();
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        cef::shutdown();
        self.started = false;
    }

    fn is_ready(&self) -> bool {
        self.started && CONTEXT_READY.load(Ordering::SeqCst)
    }

    fn pump(&mut self) {
        if !self.started {
            return;
        }
        // Only enter Chromium's loop when its scheduler asked for it; otherwise
        // the host loop sleeps and never touches CEF.
        loop {
            let due = PUMP_DUE_MS.load(Ordering::SeqCst);
            tracing::trace!("cef: pump check due={due} now={}", now_ms());
            if due < 0 || now_ms() < due {
                // Some release builds never receive OnScheduleMessagePumpWork;
                // keep CEF advancing at ~60 Hz so pages still load and paint.
                let now = now_ms();
                let interval = fallback_interval_ms(LAST_SCHEDULE_MS.load(Ordering::Relaxed), now);
                if now - LAST_FALLBACK_MS.load(Ordering::Relaxed) >= interval {
                    LAST_FALLBACK_MS.store(now, Ordering::Relaxed);
                    tracing::trace!("cef: fallback pump at {now}");
                    do_message_loop_work();
                }
                return;
            }
            if PUMP_DUE_MS
                .compare_exchange(due, -1, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                let now = now_ms();
                tracing::trace!("cef: do_message_loop_work at {now}");
                LAST_FALLBACK_MS.store(now, Ordering::Relaxed);
                do_message_loop_work();
                return;
            }
        }
    }

    fn next_pump_in(&self) -> Option<Duration> {
        if !self.started {
            return None;
        }
        let now = now_ms();
        let due = PUMP_DUE_MS.load(Ordering::SeqCst);
        let next = if due >= 0 {
            due
        } else {
            let interval = fallback_interval_ms(LAST_SCHEDULE_MS.load(Ordering::Relaxed), now);
            LAST_FALLBACK_MS.load(Ordering::Relaxed) + interval
        };
        Some(Duration::from_millis((next - now).max(0) as u64))
    }

    fn create_browser(
        &mut self,
        tab_id: TabId,
        parent: ParentView,
        bounds: ViewRect,
        private: bool,
    ) -> Result<(), BrowserError> {
        if !self.is_ready() {
            return Err(BrowserError::NotInitialized);
        }
        if parent.is_null() {
            return Err(BrowserError::Startup("parent view is null".into()));
        }
        if BROWSERS.with(|browsers| browsers.borrow().contains_key(&tab_id)) {
            return Ok(());
        }

        let window_info = WindowInfo {
            runtime_style: RuntimeStyle::ALLOY,
            ..Default::default()
        }
        .set_as_child(
            parent.as_raw(),
            &Rect {
                x: bounds.x,
                y: bounds.y,
                width: bounds.width.max(1),
                height: bounds.height.max(1),
            },
        );

        if private && !self.private_contexts.contains_key(&tab_id) {
            let settings = RequestContextSettings {
                cache_path: CefString::from(""),
                persist_session_cookies: 0,
                ..Default::default()
            };
            let Some(context) = request_context_create_context(Some(&settings), None) else {
                return Err(BrowserError::Startup(
                    "failed to create the private request context".into(),
                ));
            };
            tracing::debug!("cef: tab {tab_id} private request context created");
            self.private_contexts.insert(tab_id, context);
        }

        let mut client = CefClientImpl::new(self.download_dir.clone());
        let url = CefString::from("about:blank");
        let private_context = if private {
            self.private_contexts.get_mut(&tab_id)
        } else {
            None
        };
        let browser = browser_host_create_browser_sync(
            Some(&window_info),
            Some(&mut client),
            Some(&url),
            Some(&BrowserSettings::default()),
            None,
            private_context,
        )
        .ok_or_else(|| BrowserError::Startup("browser creation returned null".into()))?;

        if let Some(host) = browser.host() {
            let handle = host.window_handle();
            platform_view::enable_autoresize(handle);
            platform_view::send_to_back(handle);
            tracing::debug!("cef: tab {tab_id} view {:#x}", handle as usize);
        }

        STATES.with(|states| {
            states.borrow_mut().insert(
                tab_id,
                NavigationState {
                    url: "about:blank".into(),
                    ..Default::default()
                },
            );
        });
        BROWSERS.with(|browsers| browsers.borrow_mut().insert(tab_id, browser));
        schedule_pump(0);
        Ok(())
    }

    fn navigate(&mut self, tab_id: TabId, url: &str) -> Result<(), BrowserError> {
        Self::with_browser(tab_id, |browser| match browser.main_frame() {
            Some(frame) => frame.load_url(Some(&CefString::from(url))),
            None => tracing::warn!("cef: tab {tab_id} has no main frame yet"),
        })?;
        schedule_pump(0);
        Ok(())
    }

    fn go_back(&mut self, tab_id: TabId) -> Result<(), BrowserError> {
        Self::with_browser(tab_id, |browser| browser.go_back())
    }

    fn go_forward(&mut self, tab_id: TabId) -> Result<(), BrowserError> {
        Self::with_browser(tab_id, |browser| browser.go_forward())
    }

    fn reload(&mut self, tab_id: TabId) -> Result<(), BrowserError> {
        Self::with_browser(tab_id, |browser| browser.reload())
    }

    fn stop(&mut self, tab_id: TabId) -> Result<(), BrowserError> {
        Self::with_browser(tab_id, |browser| browser.stop_load())
    }

    fn find(
        &mut self,
        tab_id: TabId,
        query: &str,
        forward: bool,
        find_next: bool,
    ) -> Result<(), BrowserError> {
        Self::with_browser(tab_id, |browser| {
            if let Some(host) = browser.host() {
                host.find(
                    Some(&CefString::from(query)),
                    i32::from(forward),
                    0,
                    i32::from(find_next),
                );
            }
        })
    }

    fn stop_finding(&mut self, tab_id: TabId, keep_selection: bool) -> Result<(), BrowserError> {
        Self::with_browser(tab_id, |browser| {
            if let Some(host) = browser.host() {
                // CEF's flag is the opposite of Electron's "keepSelection".
                host.stop_finding(i32::from(!keep_selection));
            }
        })
    }

    fn reload_ignore_cache(&mut self, tab_id: TabId) -> Result<(), BrowserError> {
        Self::with_browser(tab_id, |browser| {
            browser.reload_ignore_cache();
        })
    }

    fn pause_download(&mut self, file: &str) -> Result<(), BrowserError> {
        if handlers::pause_download(file) {
            Ok(())
        } else {
            Err(BrowserError::UnknownDownload(file.to_string()))
        }
    }

    fn resume_download(&mut self, file: &str) -> Result<(), BrowserError> {
        if handlers::resume_download(file) {
            Ok(())
        } else {
            Err(BrowserError::UnknownDownload(file.to_string()))
        }
    }

    fn cancel_download(&mut self, file: &str) -> Result<(), BrowserError> {
        if handlers::cancel_download(file) {
            Ok(())
        } else {
            Err(BrowserError::UnknownDownload(file.to_string()))
        }
    }

    fn set_zoom_level(&mut self, tab_id: TabId, level: f64) -> Result<(), BrowserError> {
        Self::with_browser(tab_id, |browser| {
            if let Some(host) = browser.host() {
                host.set_zoom_level(level);
            }
        })
    }

    fn set_focus(&mut self, tab_id: TabId, focused: bool) -> Result<(), BrowserError> {
        Self::with_browser(tab_id, |browser| {
            if let Some(host) = browser.host() {
                if focused {
                    // SetFocus only updates Chromium's internal focus; AppKit
                    // still needs the view as first responder for key events and
                    // the input method.
                    let handle = host.window_handle();
                    let ok = platform_view::make_first_responder(handle);
                    tracing::debug!("cef: tab {tab_id} focus=true first_responder={ok}");
                }
                host.set_focus(i32::from(focused));
            }
        })
    }

    fn set_visible(&mut self, tab_id: TabId, visible: bool) -> Result<(), BrowserError> {
        let handle = self.view_handle(tab_id)?;
        if visible {
            platform_view::send_to_back(handle);
        }
        platform_view::set_hidden(handle, !visible);
        if visible {
            platform_view::force_redraw(handle);
        }
        tracing::debug!("cef: tab {tab_id} visible={visible}");
        Ok(())
    }

    fn execute_script(&mut self, tab_id: TabId, code: &str) -> Result<(), BrowserError> {
        Self::with_browser(tab_id, |browser| {
            if let Some(frame) = browser.main_frame() {
                frame.execute_java_script(
                    Some(&CefString::from(code)),
                    Some(&CefString::from("")),
                    0,
                );
            }
        })
    }

    fn close_browser(&mut self, tab_id: TabId) -> Result<(), BrowserError> {
        let browser = BROWSERS
            .with(|browsers| browsers.borrow_mut().remove(&tab_id))
            .ok_or(BrowserError::UnknownTab(tab_id))?;
        if let Some(host) = browser.host() {
            host.close_browser(1);
        }
        self.private_contexts.remove(&tab_id);
        STATES.with(|states| states.borrow_mut().remove(&tab_id));
        Ok(())
    }

    fn resize(&mut self, tab_id: TabId, bounds: ViewRect) -> Result<(), BrowserError> {
        let handle = self.view_handle(tab_id)?;
        platform_view::set_frame(handle, bounds);
        // AppKit resizes the NSView, but Chromium's viewport and compositor
        // only follow after WasResized; screen info covers Retina/DPI changes.
        Self::with_browser(tab_id, |browser| {
            if let Some(host) = browser.host() {
                host.was_resized();
                host.notify_screen_info_changed();
            }
        })?;
        tracing::debug!("cef: tab {tab_id} resize {bounds:?}");
        Ok(())
    }

    fn take_events(&mut self) -> Vec<BrowserEvent> {
        QUEUE.with(|queue| std::mem::take(&mut *queue.borrow_mut()))
    }
}
