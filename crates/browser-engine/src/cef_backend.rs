//! CEF backend (macOS, behind the `cef` feature).
//!
//! Design constraints proven by the 2026-11-26 spike:
//! - CEF must run with `external_message_pump`; the host owns NSApplication and
//!   calls `pump()` on the main thread.
//! - The browser is an NSView subview (`WindowInfo::set_as_child`) of the host
//!   window's view; rects use that view's (bottom-left) coordinate space.
//! - macOS requires an app bundle with `<name> Helper*.app` bundles; helper
//!   processes exit from `initialize()` after `execute_process`.

use crate::{
    BrowserEngine, BrowserError, BrowserEvent, NavigationState, ParentView, TabId, ViewRect,
};
use cef::args::Args;
use cef::*;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

static CONTEXT_READY: AtomicBool = AtomicBool::new(false);

thread_local! {
    static QUEUE: RefCell<Vec<BrowserEvent>> = const { RefCell::new(Vec::new()) };
    static STATES: RefCell<BTreeMap<TabId, NavigationState>> = const { RefCell::new(BTreeMap::new()) };
    static BROWSERS: RefCell<BTreeMap<TabId, Browser>> = const { RefCell::new(BTreeMap::new()) };
}

fn push_event(event: BrowserEvent) {
    QUEUE.with(|queue| queue.borrow_mut().push(event));
}

fn tab_for(browser: &mut Browser) -> Option<TabId> {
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
    }
}

wrap_browser_process_handler! {
    struct CefBrowserProcessHandler;
    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            CONTEXT_READY.store(true, Ordering::SeqCst);
        }
    }
}

wrap_client! {
    struct CefClientImpl;
    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(CefLifeSpanHandler::new())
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
    }
}

wrap_find_handler! {
    struct CefFindHandler;
    impl FindHandler {
        fn on_find_result(
            &self,
            browser: Option<&mut Browser>,
            _identifier: i32,
            count: i32,
            _selection_rect: Option<&Rect>,
            active_match_ordinal: i32,
            final_update: i32,
        ) {
            let Some(tab_id) = browser.and_then(tab_for) else {
                return;
            };
            // Chromium reports intermediate updates while the search runs; only
            // the final one carries the settled count.
            if final_update != 0 {
                push_event(BrowserEvent::FindResult {
                    tab_id,
                    count,
                    active: active_match_ordinal,
                });
            }
        }
    }
}

wrap_life_span_handler! {
    struct CefLifeSpanHandler;
    impl LifeSpanHandler {
        fn do_close(&self, _browser: Option<&mut Browser>) -> i32 {
            1
        }
    }
}

wrap_load_handler! {
    struct CefLoadHandler;
    impl LoadHandler {
        fn on_loading_state_change(
            &self,
            browser: Option<&mut Browser>,
            is_loading: i32,
            can_go_back: i32,
            can_go_forward: i32,
        ) {
            let Some(tab_id) = browser.and_then(tab_for) else {
                return;
            };
            update_state(tab_id, |state| {
                state.is_loading = is_loading != 0;
                state.can_go_back = can_go_back != 0;
                state.can_go_forward = can_go_forward != 0;
            });
        }

        fn on_load_end(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _http_status_code: i32,
        ) {
            let Some(tab_id) = browser.and_then(tab_for) else {
                return;
            };
            update_state(tab_id, |state| state.is_loading = false);
            push_event(BrowserEvent::LoadFinished { tab_id });
        }

        fn on_load_error(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            error_code: Errorcode,
            error_text: Option<&CefString>,
            failed_url: Option<&CefString>,
        ) {
            let Some(tab_id) = browser.and_then(tab_for) else {
                return;
            };
            push_event(BrowserEvent::LoadFailed {
                tab_id,
                message: format!(
                    "{error_code:?}: {} ({})",
                    error_text.map(ToString::to_string).unwrap_or_default(),
                    failed_url.map(ToString::to_string).unwrap_or_default()
                ),
            });
        }
    }
}

wrap_display_handler! {
    struct CefDisplayHandler;
    impl DisplayHandler {
        fn on_address_change(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            url: Option<&CefString>,
        ) {
            let Some(tab_id) = browser.and_then(tab_for) else {
                return;
            };
            let url = url.map(ToString::to_string).unwrap_or_default();
            update_state(tab_id, |state| state.url = url);
        }

        fn on_console_message(
            &self,
            _browser: Option<&mut Browser>,
            _level: LogSeverity,
            message: Option<&CefString>,
            _source: Option<&CefString>,
            _line: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            if let Some(message) = message {
                tracing::debug!("page console: {message}");
            }
            1
        }

        fn on_title_change(
            &self,
            browser: Option<&mut Browser>,
            title: Option<&CefString>,
        ) {
            let Some(tab_id) = browser.and_then(tab_for) else {
                return;
            };
            let title = title.map(ToString::to_string).unwrap_or_default();
            update_state(tab_id, |state| state.title = title);
        }
    }
}

pub struct CefEngine {
    cache_dir: PathBuf,
    started: bool,
    /// Shared in-memory request context for every private tab of this run.
    private_context: Option<RequestContext>,
    _loader: Option<library_loader::LibraryLoader>,
}

impl CefEngine {
    pub fn new(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            started: false,
            private_context: None,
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
        execute_process(Some(args.as_main_args()), None::<&mut App>, ptr::null_mut());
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
        let ret = execute_process(Some(&main_args), Some(&mut app), ptr::null_mut());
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
            Some(&main_args),
            Some(&settings),
            Some(&mut app),
            ptr::null_mut(),
        ) != 1
        {
            return Err(BrowserError::Startup("cef initialize failed".into()));
        }

        tracing::info!("cef: initialize returned");
        self.started = true;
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
        if self.started {
            do_message_loop_work();
        }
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

        if private && self.private_context.is_none() {
            let settings = RequestContextSettings {
                cache_path: CefString::from(""),
                persist_session_cookies: 0,
                ..Default::default()
            };
            self.private_context = request_context_create_context(Some(&settings), None);
            if self.private_context.is_none() {
                return Err(BrowserError::Startup(
                    "failed to create the private request context".into(),
                ));
            }
            tracing::info!("cef: in-memory private request context created");
        }

        let mut client = CefClientImpl::new();
        let url = CefString::from("about:blank");
        let mut private_context = if private {
            self.private_context.as_mut()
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
        Ok(())
    }

    fn navigate(&mut self, tab_id: TabId, url: &str) -> Result<(), BrowserError> {
        Self::with_browser(tab_id, |browser| {
            if let Some(frame) = browser.main_frame() {
                frame.load_url(Some(&CefString::from(url)));
            }
        })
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
                host.set_focus(i32::from(focused));
            }
        })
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
        STATES.with(|states| states.borrow_mut().remove(&tab_id));
        Ok(())
    }

    fn resize(&mut self, tab_id: TabId, _bounds: ViewRect) -> Result<(), BrowserError> {
        Self::with_browser(tab_id, |browser| {
            if let Some(host) = browser.host() {
                host.was_resized();
            }
        })
    }

    fn take_events(&mut self) -> Vec<BrowserEvent> {
        QUEUE.with(|queue| std::mem::take(&mut *queue.borrow_mut()))
    }
}
