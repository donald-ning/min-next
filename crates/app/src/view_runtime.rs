//! Per-tab CEF view lifetimes.
//!
//! Views are created on first activation and then kept alive per tab; switching
//! only hides one NSView and shows another, so page state, scroll position and
//! the back/forward stack survive. Creation is deferred to the end of the
//! command batch so a following `Navigate` is not applied twice.

use browser_engine::{BrowserEngine, BrowserError, ParentView, TabId, ViewRect};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(crate) struct ViewRuntime {
    active: Option<TabId>,
    live: BTreeSet<TabId>,
    pending: BTreeMap<TabId, String>,
    bounds: Option<ViewRect>,
}

impl ViewRuntime {
    pub(crate) fn active(&self) -> Option<TabId> {
        self.active
    }

    /// True when the active tab has no browser yet and must be attached.
    pub(crate) fn needs_attach(&self) -> bool {
        self.active.is_some_and(|tab| !self.live.contains(&tab))
    }

    /// Marks `tab` active and toggles visibility. Never creates or navigates.
    pub(crate) fn activate(&mut self, engine: &mut dyn BrowserEngine, tab: TabId) {
        if self.active == Some(tab) {
            return;
        }
        if let Some(previous) = self.active
            && self.live.contains(&previous)
        {
            let _ = engine.set_visible(previous, false);
            let _ = engine.set_focus(previous, false);
        }
        self.active = Some(tab);
        if self.live.contains(&tab) {
            let _ = engine.set_visible(tab, true);
        }
    }

    /// Live views navigate immediately (hidden tabs keep loading); a tab that
    /// has no browser yet remembers the URL for `ensure`.
    pub(crate) fn navigate(&mut self, engine: &mut dyn BrowserEngine, tab: TabId, url: &str) {
        if self.live.contains(&tab) {
            tracing::debug!("tab {tab}: navigate {url}");
            if let Err(error) = engine.navigate(tab, url) {
                tracing::debug!("navigate {tab}: {error}");
            }
        } else {
            tracing::debug!("tab {tab}: queue {url}");
            self.pending.insert(tab, url.to_string());
        }
    }

    pub(crate) fn close(&mut self, engine: &mut dyn BrowserEngine, tab: TabId) {
        self.pending.remove(&tab);
        if self.live.remove(&tab) {
            let _ = engine.close_browser(tab);
        }
        if self.active == Some(tab) {
            self.active = None;
        }
    }

    /// Creates the active tab's browser on first use. Returns true when a view
    /// was created, so the caller can hand focus to the page.
    pub(crate) fn ensure(
        &mut self,
        engine: &mut dyn BrowserEngine,
        parent: ParentView,
        bounds: ViewRect,
        private: bool,
        zoom_level: f64,
        editor_open: bool,
        fallback_url: &str,
    ) -> bool {
        let Some(tab) = self.active else {
            return false;
        };
        if self.live.contains(&tab) {
            return false;
        }
        match engine.create_browser(tab, parent, bounds, private) {
            Ok(()) => {}
            Err(BrowserError::NotInitialized) => return false,
            Err(error) => {
                tracing::warn!("tab {tab}: browser creation failed: {error}");
                return false;
            }
        }
        self.live.insert(tab);
        self.bounds = Some(bounds);
        let _ = engine.set_visible(tab, true);
        let _ = engine.set_zoom_level(tab, zoom_level);
        let _ = engine.set_focus(tab, !editor_open);
        let url = self
            .pending
            .remove(&tab)
            .unwrap_or_else(|| fallback_url.to_string());
        let url = if url.is_empty() { "about:blank" } else { &url };
        if let Err(error) = engine.navigate(tab, url) {
            tracing::warn!("navigation failed: {error}");
        }
        tracing::info!("tab {tab}: view attached; navigating to {url}");
        true
    }

    /// Applies a host size change to every live view. No-op while the content
    /// area keeps its size (the common case, polled from the pump).
    pub(crate) fn resize_if_changed(&mut self, engine: &mut dyn BrowserEngine, bounds: ViewRect) {
        if self.bounds == Some(bounds) {
            return;
        }
        self.bounds = Some(bounds);
        for tab in &self.live {
            let _ = engine.resize(*tab, bounds);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_engine::MockBrowserEngine;

    fn ensure(runtime: &mut ViewRuntime, engine: &mut MockBrowserEngine, url: &str) {
        runtime.ensure(
            engine,
            ParentView::NONE,
            ViewRect::default(),
            false,
            0.0,
            false,
            url,
        );
    }

    #[test]
    fn switching_keeps_the_page_and_does_not_reload() {
        let mut engine = MockBrowserEngine::default();
        let mut views = ViewRuntime::default();

        views.activate(&mut engine, 1);
        ensure(&mut views, &mut engine, "https://a.example");
        views.activate(&mut engine, 2);
        ensure(&mut views, &mut engine, "https://b.example");

        assert_eq!(engine.navigation_count(1), 1);
        assert_eq!(engine.is_visible(1), Some(false));
        assert_eq!(engine.is_visible(2), Some(true));

        views.activate(&mut engine, 1);
        assert_eq!(engine.is_visible(1), Some(true));
        assert_eq!(engine.is_visible(2), Some(false));
        assert_eq!(engine.navigation_count(1), 1, "tab 1 must not reload");
        assert_eq!(engine.navigation_count(2), 1);
        assert_eq!(views.active(), Some(1));
    }

    #[test]
    fn hidden_live_tab_navigates_in_place() {
        let mut engine = MockBrowserEngine::default();
        let mut views = ViewRuntime::default();
        views.activate(&mut engine, 1);
        ensure(&mut views, &mut engine, "https://a.example");
        views.activate(&mut engine, 2);
        ensure(&mut views, &mut engine, "https://b.example");

        views.navigate(&mut engine, 1, "https://a.example/two");
        assert_eq!(engine.navigation_count(1), 2);
    }

    #[test]
    fn pending_url_is_applied_once_on_attach() {
        let mut engine = MockBrowserEngine::default();
        let mut views = ViewRuntime::default();
        views.activate(&mut engine, 3);
        views.navigate(&mut engine, 3, "https://c.example");
        assert_eq!(engine.navigation_count(3), 0);

        ensure(&mut views, &mut engine, "about:blank");
        assert_eq!(engine.navigation_count(3), 1);
        assert_eq!(engine.is_visible(3), Some(true));
        assert!(!views.needs_attach());

        views.navigate(&mut engine, 3, "https://c.example/two");
        assert_eq!(engine.navigation_count(3), 2);
    }

    #[test]
    fn close_destroys_only_live_views() {
        let mut engine = MockBrowserEngine::default();
        let mut views = ViewRuntime::default();
        views.activate(&mut engine, 1);
        ensure(&mut views, &mut engine, "https://a.example");
        views.activate(&mut engine, 2);
        views.navigate(&mut engine, 2, "https://b.example");

        views.close(&mut engine, 2);
        assert_eq!(engine.navigation_count(2), 0);
        views.close(&mut engine, 1);
        assert_eq!(engine.is_visible(1), None);
        assert_eq!(views.active(), None);
    }

    #[test]
    fn resize_tracks_the_content_area() {
        let mut engine = MockBrowserEngine::default();
        let mut views = ViewRuntime::default();
        views.activate(&mut engine, 1);
        ensure(&mut views, &mut engine, "https://a.example");

        let bounds = ViewRect {
            x: 0,
            y: 0,
            width: 800,
            height: 600,
        };
        views.resize_if_changed(&mut engine, bounds);
        views.resize_if_changed(&mut engine, bounds);
        assert_eq!(views.bounds, Some(bounds));
    }
}
