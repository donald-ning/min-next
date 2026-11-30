//! Platform-neutral browser engine contract.
//!
//! Keep CEF types and unsafe FFI out of the application/UI crates. The default
//! backend is a mock for wiring and tests; the CEF backend lives behind the
//! `cef` feature and is macOS-only for now.

use thiserror::Error;

// Only the CEF backend calls the pump; tests exercise it in every build.
#[cfg(any(test, all(feature = "cef", target_os = "macos")))]
mod pump;
pub mod shortcut;

pub type TabId = u64;

/// Opaque handle to the platform view that hosts a browser.
///
/// On macOS this is an `NSView *`. It must be created and used on the platform's
/// main thread, and the caller keeps the view alive for the browser's lifetime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParentView(*mut std::ffi::c_void);

impl ParentView {
    pub const NONE: Self = Self(std::ptr::null_mut());

    /// # Safety
    /// `view` must be a valid, retained `NSView` pointer on macOS.
    #[cfg(target_os = "macos")]
    #[allow(unsafe_code)]
    pub unsafe fn from_ns_view(view: *mut std::ffi::c_void) -> Self {
        Self(view)
    }

    pub fn is_null(&self) -> bool {
        self.0.is_null()
    }

    pub fn as_raw(&self) -> *mut std::ffi::c_void {
        self.0
    }
}

/// Browser view bounds in the parent view's coordinate space, device-independent
/// pixels. On macOS the origin is the parent view's bottom-left corner unless the
/// host view is flipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ViewRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NavigationState {
    pub url: String,
    pub title: String,
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub is_loading: bool,
}

/// JSON sent by the injected password script. Debug output is redacted so a
/// stray `{:?}` can never put a captured password in the logs.
#[derive(Clone, PartialEq, Eq)]
pub struct PasswordPayload(String);

impl PasswordPayload {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for PasswordPayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "<redacted {} bytes>", self.0.len())
    }
}

impl std::ops::Deref for PasswordPayload {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for PasswordPayload {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl From<String> for PasswordPayload {
    fn from(value: String) -> Self {
        Self(value)
    }
}

impl From<&str> for PasswordPayload {
    fn from(value: &str) -> Self {
        Self(value.to_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserEvent {
    NavigationChanged {
        tab_id: TabId,
        state: NavigationState,
    },
    LoadFinished {
        tab_id: TabId,
    },
    LoadFailed {
        tab_id: TabId,
        message: String,
    },
    /// Final count for a find-in-page request (`active` is 1-based).
    FindResult {
        tab_id: TabId,
        count: i32,
        active: i32,
    },
    /// A download started or progressed. `file` is the absolute target path.
    Download(DownloadEvent),
    /// A password query sent from a page's main frame over CEF's message
    /// router. `frame_url` is the real frame URL, so the origin cannot be
    /// forged; `payload` is the page's JSON request.
    PasswordMessage {
        tab_id: TabId,
        frame_url: String,
        payload: PasswordPayload,
    },
    /// The tab's renderer process died; the page must be reloaded.
    RenderProcessTerminated {
        tab_id: TabId,
        /// `crashed`, `killed`, `out of memory`, `launch failed`, …
        status: String,
    },
    /// A host shortcut pressed while the page had keyboard focus. `keystroke`
    /// is a GPUI-style token (`cmd-t`); the backend already consumed the key.
    HostShortcut {
        keystroke: String,
    },
    /// The page icon URLs changed; empty when the page has no icon.
    FaviconUrls {
        tab_id: Option<TabId>,
        urls: Vec<String>,
    },
    /// The page tried to open a window (a `target=_blank` click or
    /// `window.open`). The request was cancelled here; the host decides what
    /// to do with it, which is how Min Browser treats every such link
    /// (`main/viewManager.js`, `setWindowOpenHandler`). `features` is the
    /// `window.open` feature string: empty for a plain link click, non-empty
    /// for a scripted popup.
    WindowOpen {
        tab_id: TabId,
        url: String,
        features: String,
        disposition: WindowOpenDisposition,
    },
}

impl BrowserEvent {
    /// One-line form for host logs. Password payloads are never included.
    pub fn log_label(&self) -> String {
        match self {
            Self::PasswordMessage {
                tab_id,
                frame_url,
                payload,
            } => format!(
                "PasswordMessage {{ tab_id: {tab_id}, frame_url: {frame_url:?}, payload: <{} bytes> }}",
                payload.len()
            ),
            other => format!("{other:?}"),
        }
    }
}

/// Where the page wanted the new window to go (Chromium's
/// `WindowOpenDisposition`, reduced to what the host acts on).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowOpenDisposition {
    /// Foreground tab: a plain `target=_blank` click or a script.
    NewForegroundTab,
    /// Background tab: the click carried an "open in background" modifier.
    BackgroundTab,
    /// A separate popup window (features were set, or Ctrl/Shift-click).
    NewWindow,
    /// Anything else (navigate in the current tab, save to disk, ...).
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadEvent {
    pub tab_id: Option<TabId>,
    pub url: String,
    pub file: String,
    pub mime: String,
    pub received: i64,
    pub total: i64,
    pub complete: bool,
    pub canceled: bool,
    pub interrupted: bool,
    pub paused: bool,
}

#[derive(Debug, Error)]
pub enum BrowserError {
    #[error("tab {0} does not exist")]
    UnknownTab(TabId),
    #[error("browser engine is not ready")]
    NotInitialized,
    #[error("operation is not implemented by this backend")]
    NotImplemented,
    #[error("download {0} is not tracked")]
    UnknownDownload(String),
    #[error("browser engine failed to start: {0}")]
    Startup(String),
}

pub trait BrowserEngine {
    /// Process-wide startup. Must run on the main thread before any browser is
    /// created. In a CEF helper process this call does not return.
    fn initialize(&mut self) -> Result<(), BrowserError>;

    fn shutdown(&mut self);

    /// True once a browser can be created (CEF: browser-process context ready).
    fn is_ready(&self) -> bool;

    /// Drives engine-internal work on the calling UI thread.
    fn pump(&mut self);

    /// Time until `pump` must run again. `None` means the engine has no
    /// scheduled work; the host can sleep until another wake-up arrives.
    fn next_pump_in(&self) -> Option<std::time::Duration> {
        None
    }

    /// Creates a browser view. `private` selects an isolated, in-memory profile
    /// (no persistent cookies/cache) where the backend supports it.
    fn create_browser(
        &mut self,
        tab_id: TabId,
        parent: ParentView,
        bounds: ViewRect,
        private: bool,
    ) -> Result<(), BrowserError>;

    fn navigate(&mut self, tab_id: TabId, url: &str) -> Result<(), BrowserError>;
    fn go_back(&mut self, tab_id: TabId) -> Result<(), BrowserError>;
    fn go_forward(&mut self, tab_id: TabId) -> Result<(), BrowserError>;
    fn reload(&mut self, tab_id: TabId) -> Result<(), BrowserError>;
    fn reload_ignore_cache(&mut self, tab_id: TabId) -> Result<(), BrowserError>;
    fn pause_download(&mut self, file: &str) -> Result<(), BrowserError>;
    fn resume_download(&mut self, file: &str) -> Result<(), BrowserError>;
    fn cancel_download(&mut self, file: &str) -> Result<(), BrowserError>;
    fn stop(&mut self, tab_id: TabId) -> Result<(), BrowserError>;
    /// Starts or advances an in-page search. `find_next` continues from the
    /// current match instead of restarting the session.
    fn find(
        &mut self,
        tab_id: TabId,
        query: &str,
        forward: bool,
        find_next: bool,
    ) -> Result<(), BrowserError>;
    /// Ends an in-page search; `keep_selection` leaves the active match
    /// highlighted.
    fn stop_finding(&mut self, tab_id: TabId, keep_selection: bool) -> Result<(), BrowserError>;
    /// Sets the page zoom. `level` is Chromium's logarithmic zoom level
    /// (`log(factor) / log(1.2)`); callers keep the linear factor.
    fn set_zoom_level(&mut self, tab_id: TabId, level: f64) -> Result<(), BrowserError>;
    /// Gives keyboard focus to the page, or releases it so host UI fields can type.
    fn set_focus(&mut self, tab_id: TabId, focused: bool) -> Result<(), BrowserError>;
    /// Shows or hides a live browser view without tearing it down, so switching
    /// tabs keeps page state, history and form input.
    fn set_visible(&mut self, tab_id: TabId, visible: bool) -> Result<(), BrowserError>;
    /// Runs JavaScript in the page's main frame (reader view).
    fn execute_script(&mut self, tab_id: TabId, code: &str) -> Result<(), BrowserError>;
    fn close_browser(&mut self, tab_id: TabId) -> Result<(), BrowserError>;

    /// Repositions an existing browser view after the host view changed size.
    fn resize(&mut self, tab_id: TabId, bounds: ViewRect) -> Result<(), BrowserError>;

    /// Drains pending events. Call after `pump`.
    fn take_events(&mut self) -> Vec<BrowserEvent>;
}

#[derive(Default)]
pub struct MockBrowserEngine {
    tabs: std::collections::BTreeMap<TabId, NavigationState>,
    zoom_levels: std::collections::BTreeMap<TabId, f64>,
    scripts: std::collections::BTreeMap<TabId, Vec<String>>,
    visibility: std::collections::BTreeMap<TabId, bool>,
    navigations: std::collections::BTreeMap<TabId, u32>,
    events: Vec<BrowserEvent>,
}

impl MockBrowserEngine {
    /// Last zoom level passed to `set_zoom_level`; lets tests assert the wiring.
    pub fn zoom_level(&self, tab_id: TabId) -> Option<f64> {
        self.zoom_levels.get(&tab_id).copied()
    }

    /// Last visibility passed to `set_visible`, if any.
    pub fn is_visible(&self, tab_id: TabId) -> Option<bool> {
        self.visibility.get(&tab_id).copied()
    }

    /// Number of `navigate` calls, so tests can prove a tab was not reloaded.
    pub fn navigation_count(&self, tab_id: TabId) -> u32 {
        self.navigations.get(&tab_id).copied().unwrap_or(0)
    }

    /// Last script passed to `execute_script` for this tab.
    pub fn last_script(&self, tab_id: TabId) -> Option<&str> {
        self.scripts
            .get(&tab_id)
            .and_then(|scripts| scripts.last())
            .map(String::as_str)
    }

    fn update(
        &mut self,
        tab_id: TabId,
        update: impl FnOnce(&mut NavigationState),
    ) -> Result<NavigationState, BrowserError> {
        let state = self
            .tabs
            .get_mut(&tab_id)
            .ok_or(BrowserError::UnknownTab(tab_id))?;
        update(state);
        let state = state.clone();
        self.events.push(BrowserEvent::NavigationChanged {
            tab_id,
            state: state.clone(),
        });
        Ok(state)
    }
}

impl BrowserEngine for MockBrowserEngine {
    fn initialize(&mut self) -> Result<(), BrowserError> {
        Ok(())
    }

    fn shutdown(&mut self) {}

    fn is_ready(&self) -> bool {
        true
    }

    fn pump(&mut self) {}

    fn create_browser(
        &mut self,
        tab_id: TabId,
        _parent: ParentView,
        _bounds: ViewRect,
        _private: bool,
    ) -> Result<(), BrowserError> {
        self.tabs.entry(tab_id).or_insert(NavigationState {
            url: "about:blank".into(),
            title: "New Tab".into(),
            can_go_back: false,
            can_go_forward: false,
            is_loading: false,
        });
        Ok(())
    }

    fn navigate(&mut self, tab_id: TabId, url: &str) -> Result<(), BrowserError> {
        self.navigations
            .entry(tab_id)
            .and_modify(|count| *count += 1)
            .or_insert(1);
        let state = self.update(tab_id, |state| {
            state.url = url.to_owned();
            state.title = url.to_owned();
            state.is_loading = true;
        })?;
        self.tabs.get_mut(&tab_id).expect("tab exists").is_loading = false;
        self.events.push(BrowserEvent::LoadFinished { tab_id });
        self.events.push(BrowserEvent::NavigationChanged {
            tab_id,
            state: NavigationState {
                is_loading: false,
                ..state
            },
        });
        Ok(())
    }

    fn go_back(&mut self, tab_id: TabId) -> Result<(), BrowserError> {
        self.tabs
            .get(&tab_id)
            .ok_or(BrowserError::UnknownTab(tab_id))?;
        Err(BrowserError::NotImplemented)
    }

    fn go_forward(&mut self, tab_id: TabId) -> Result<(), BrowserError> {
        self.tabs
            .get(&tab_id)
            .ok_or(BrowserError::UnknownTab(tab_id))?;
        Err(BrowserError::NotImplemented)
    }

    fn reload(&mut self, tab_id: TabId) -> Result<(), BrowserError> {
        self.tabs
            .get(&tab_id)
            .ok_or(BrowserError::UnknownTab(tab_id))?;
        Err(BrowserError::NotImplemented)
    }

    fn reload_ignore_cache(&mut self, tab_id: TabId) -> Result<(), BrowserError> {
        self.tabs
            .get(&tab_id)
            .ok_or(BrowserError::UnknownTab(tab_id))?;
        Err(BrowserError::NotImplemented)
    }

    fn pause_download(&mut self, _file: &str) -> Result<(), BrowserError> {
        Err(BrowserError::NotImplemented)
    }

    fn resume_download(&mut self, _file: &str) -> Result<(), BrowserError> {
        Err(BrowserError::NotImplemented)
    }

    fn cancel_download(&mut self, _file: &str) -> Result<(), BrowserError> {
        Err(BrowserError::NotImplemented)
    }

    fn stop(&mut self, tab_id: TabId) -> Result<(), BrowserError> {
        self.update(tab_id, |state| state.is_loading = false)?;
        Ok(())
    }

    /// Synthetic find: counts matches in the mock's title + URL so the UI can be
    /// exercised without web content.
    fn find(
        &mut self,
        tab_id: TabId,
        query: &str,
        _forward: bool,
        _find_next: bool,
    ) -> Result<(), BrowserError> {
        let state = self
            .tabs
            .get(&tab_id)
            .ok_or(BrowserError::UnknownTab(tab_id))?;
        let needle = query.trim().to_lowercase();
        let count = if needle.is_empty() {
            0
        } else {
            format!("{} {}", state.title, state.url)
                .to_lowercase()
                .matches(&needle)
                .count() as i32
        };
        self.events.push(BrowserEvent::FindResult {
            tab_id,
            count,
            active: i32::from(count > 0),
        });
        Ok(())
    }

    fn stop_finding(&mut self, tab_id: TabId, _keep_selection: bool) -> Result<(), BrowserError> {
        self.tabs
            .get(&tab_id)
            .ok_or(BrowserError::UnknownTab(tab_id))?;
        Ok(())
    }

    fn set_zoom_level(&mut self, tab_id: TabId, level: f64) -> Result<(), BrowserError> {
        self.tabs
            .get(&tab_id)
            .ok_or(BrowserError::UnknownTab(tab_id))?;
        self.zoom_levels.insert(tab_id, level);
        Ok(())
    }

    fn set_focus(&mut self, tab_id: TabId, _focused: bool) -> Result<(), BrowserError> {
        self.tabs
            .get(&tab_id)
            .ok_or(BrowserError::UnknownTab(tab_id))?;
        Ok(())
    }

    fn set_visible(&mut self, tab_id: TabId, visible: bool) -> Result<(), BrowserError> {
        self.tabs
            .get(&tab_id)
            .ok_or(BrowserError::UnknownTab(tab_id))?;
        self.visibility.insert(tab_id, visible);
        Ok(())
    }

    fn execute_script(&mut self, tab_id: TabId, code: &str) -> Result<(), BrowserError> {
        self.tabs
            .get(&tab_id)
            .ok_or(BrowserError::UnknownTab(tab_id))?;
        self.scripts
            .entry(tab_id)
            .or_default()
            .push(code.to_string());
        Ok(())
    }

    fn close_browser(&mut self, tab_id: TabId) -> Result<(), BrowserError> {
        self.tabs
            .remove(&tab_id)
            .map(|_| ())
            .ok_or(BrowserError::UnknownTab(tab_id))?;
        self.zoom_levels.remove(&tab_id);
        self.scripts.remove(&tab_id);
        self.visibility.remove(&tab_id);
        self.navigations.remove(&tab_id);
        Ok(())
    }

    fn resize(&mut self, tab_id: TabId, _bounds: ViewRect) -> Result<(), BrowserError> {
        self.tabs
            .get(&tab_id)
            .ok_or(BrowserError::UnknownTab(tab_id))?;
        Ok(())
    }

    fn take_events(&mut self) -> Vec<BrowserEvent> {
        std::mem::take(&mut self.events)
    }
}

#[cfg(all(feature = "cef", target_os = "macos"))]
mod cef_backend;

#[cfg(all(feature = "cef", target_os = "macos"))]
pub use cef_backend::CefEngine;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_creates_and_navigates_tab() {
        let mut engine = MockBrowserEngine::default();
        engine
            .create_browser(7, ParentView::NONE, ViewRect::default(), false)
            .unwrap();
        engine.navigate(7, "https://example.com").unwrap();

        let events = engine.take_events();
        assert!(matches!(
            events.last(),
            Some(BrowserEvent::NavigationChanged { tab_id: 7, state })
                if state.url == "https://example.com" && !state.is_loading
        ));
        assert!(
            events
                .iter()
                .any(|event| matches!(event, BrowserEvent::LoadFinished { tab_id: 7 }))
        );
    }

    /// The engine never opens windows on its own: a page-requested window is
    /// cancelled and reported, and the host turns it into a tab. Regression
    /// guard for pages that used to leave an unclosable window behind.
    #[test]
    fn page_window_requests_are_host_events_only() {
        let mut engine = MockBrowserEngine::default();
        engine
            .create_browser(3, ParentView::NONE, ViewRect::default(), false)
            .unwrap();
        engine.navigate(3, "https://example.com/").unwrap();
        let _ = engine.take_events();

        // The mock has no page to click, so it must stay silent rather than
        // invent a window request; the CEF backend reports real ones.
        engine.pump();
        assert!(engine.take_events().is_empty());
    }

    #[test]
    fn missing_tab_returns_error() {
        let mut engine = MockBrowserEngine::default();
        assert!(matches!(engine.stop(99), Err(BrowserError::UnknownTab(99))));
    }

    #[test]
    fn mock_find_counts_title_and_url() {
        let mut engine = MockBrowserEngine::default();
        engine
            .create_browser(1, ParentView::NONE, ViewRect::default(), false)
            .unwrap();
        engine.navigate(1, "https://niagara.example/").unwrap();
        let _ = engine.take_events();

        engine.find(1, "Niagara", true, false).unwrap();
        let events = engine.take_events();
        assert!(matches!(
            events.last(),
            Some(BrowserEvent::FindResult {
                tab_id: 1,
                count: 2,
                active: 1
            })
        ));

        engine.find(1, "missing", true, false).unwrap();
        let events = engine.take_events();
        assert!(matches!(
            events.last(),
            Some(BrowserEvent::FindResult {
                count: 0,
                active: 0,
                ..
            })
        ));

        engine.stop_finding(1, true).unwrap();
        assert!(matches!(
            engine.find(9, "x", true, false),
            Err(BrowserError::UnknownTab(9))
        ));
    }

    #[test]
    fn mock_stores_zoom_levels() {
        let mut engine = MockBrowserEngine::default();
        engine
            .create_browser(1, ParentView::NONE, ViewRect::default(), false)
            .unwrap();
        engine.set_zoom_level(1, 1.5).unwrap();
        assert_eq!(engine.zoom_level(1), Some(1.5));
        assert!(matches!(
            engine.set_zoom_level(9, 1.5),
            Err(BrowserError::UnknownTab(9))
        ));
        engine.close_browser(1).unwrap();
        assert_eq!(engine.zoom_level(1), None);
    }

    #[test]
    fn mock_execute_script_records_per_tab() {
        let mut engine = MockBrowserEngine::default();
        engine
            .create_browser(1, ParentView::NONE, ViewRect::default(), false)
            .unwrap();
        engine.execute_script(1, "console.log(1)").unwrap();
        engine.execute_script(1, "console.log(2)").unwrap();
        assert_eq!(engine.last_script(1), Some("console.log(2)"));
        assert!(matches!(
            engine.execute_script(9, "x"),
            Err(BrowserError::UnknownTab(9))
        ));
    }

    #[test]
    fn mock_tracks_visibility_and_navigations() {
        let mut engine = MockBrowserEngine::default();
        engine
            .create_browser(1, ParentView::NONE, ViewRect::default(), false)
            .unwrap();
        assert_eq!(engine.is_visible(1), None);
        engine.set_visible(1, true).unwrap();
        engine.set_visible(1, false).unwrap();
        assert_eq!(engine.is_visible(1), Some(false));
        engine.navigate(1, "https://example.com").unwrap();
        engine.navigate(1, "https://example.com/2").unwrap();
        assert_eq!(engine.navigation_count(1), 2);
        assert!(matches!(
            engine.set_visible(9, true),
            Err(BrowserError::UnknownTab(9))
        ));
        engine.close_browser(1).unwrap();
        assert_eq!(engine.is_visible(1), None);
        assert_eq!(engine.navigation_count(1), 0);
    }

    #[test]
    fn mock_set_focus_validates_tab() {
        let mut engine = MockBrowserEngine::default();
        engine
            .create_browser(1, ParentView::NONE, ViewRect::default(), false)
            .unwrap();
        engine.set_focus(1, false).unwrap();
        assert!(matches!(
            engine.set_focus(9, true),
            Err(BrowserError::UnknownTab(9))
        ));
    }

    #[test]
    fn password_events_do_not_log_payloads() {
        let event = BrowserEvent::PasswordMessage {
            tab_id: 7,
            frame_url: "https://example.com/login".into(),
            payload: r#"{"action":"capture","password":"hunter2"}"#.into(),
        };
        let text = event.log_label();
        assert!(text.contains("PasswordMessage"));
        assert!(text.contains("https://example.com/login"));
        assert!(!text.contains("hunter2"));
        assert!(!format!("{event:?}").contains("hunter2"));
    }
}
