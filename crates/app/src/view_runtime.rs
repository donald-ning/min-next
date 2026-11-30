//! Per-tab CEF view lifetimes.
//!
//! Views are created on first activation and then kept alive per tab; switching
//! only hides one NSView and shows another, so page state, scroll position and
//! the back/forward stack survive. Creation is deferred to the end of the
//! command batch so a following `Navigate` is not applied twice.

use browser_engine::{BrowserEngine, BrowserError, ParentView, TabId, ViewRect};
use std::collections::{BTreeMap, BTreeSet};

/// Views kept alive at once. Older inactive tabs are closed and reload their
/// URL on return; Chromium renderers cost ~100 MB each.
pub(crate) const MAX_LIVE_VIEWS: usize = 10;

pub(crate) struct ViewRuntime {
    active: Option<TabId>,
    live: BTreeSet<TabId>,
    /// Tabs whose browser is currently shown (blank tabs stay hidden).
    visible: BTreeSet<TabId>,
    pending: BTreeMap<TabId, String>,
    bounds: Option<ViewRect>,
    last_used: BTreeMap<TabId, u64>,
    clock: u64,
    limit: usize,
}

impl Default for ViewRuntime {
    fn default() -> Self {
        Self::with_limit(MAX_LIVE_VIEWS)
    }
}

impl ViewRuntime {
    pub(crate) fn with_limit(limit: usize) -> Self {
        Self {
            active: None,
            live: BTreeSet::new(),
            visible: BTreeSet::new(),
            pending: BTreeMap::new(),
            bounds: None,
            last_used: BTreeMap::new(),
            clock: 0,
            limit: limit.max(1),
        }
    }

    pub(crate) fn active(&self) -> Option<TabId> {
        self.active
    }

    pub(crate) fn is_visible(&self, tab: TabId) -> bool {
        self.visible.contains(&tab)
    }

    fn touch(&mut self, tab: TabId) {
        self.clock = self.clock.wrapping_add(1);
        self.last_used.insert(tab, self.clock);
    }

    /// Closes the least recently used inactive view above the limit. The tab
    /// itself stays open and reloads its last URL when selected again.
    fn evict_over_limit(&mut self, engine: &mut dyn BrowserEngine) {
        while self.live.len() > self.limit {
            let victim = self
                .live
                .iter()
                .copied()
                .filter(|tab| Some(*tab) != self.active)
                .min_by_key(|tab| self.last_used.get(tab).copied().unwrap_or(0));
            let Some(victim) = victim else {
                break;
            };
            self.live.remove(&victim);
            self.last_used.remove(&victim);
            self.visible.remove(&victim);
            let _ = engine.close_browser(victim);
            tracing::info!("tab {victim}: view evicted (live limit {})", self.limit);
        }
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
        // Hide every other live view, not just the previous active one. Tasks
        // and restored tabs can leave several CEF siblings shown; the old page
        // then paints on top of the new one while the tab strip shows the new
        // title.
        let others: Vec<TabId> = self
            .live
            .iter()
            .copied()
            .filter(|other| *other != tab)
            .collect();
        for other in others {
            let _ = engine.set_visible(other, false);
            let _ = engine.set_focus(other, false);
            self.visible.remove(&other);
        }
        self.active = Some(tab);
        if self.live.contains(&tab) && engine.set_visible(tab, true).is_ok() {
            self.visible.insert(tab);
        }
        self.touch(tab);
        self.evict_over_limit(engine);
    }

    /// Live views navigate immediately (hidden tabs keep loading); a tab that
    /// has no browser yet remembers the URL for `ensure`.
    pub(crate) fn navigate(&mut self, engine: &mut dyn BrowserEngine, tab: TabId, url: &str) {
        if self.live.contains(&tab) {
            tracing::debug!("tab {tab}: navigate {url}");
            if let Err(error) = engine.navigate(tab, url) {
                tracing::debug!("navigate {tab}: {error}");
            }
            // A tab created blank keeps its browser hidden so the GPUI new-tab
            // page shows; the first real navigation brings it to the front.
            if self.active == Some(tab)
                && url != "about:blank"
                && !self.is_visible(tab)
                && engine.set_visible(tab, true).is_ok()
            {
                self.visible.insert(tab);
            }
        } else {
            tracing::debug!("tab {tab}: queue {url}");
            self.pending.insert(tab, url.to_string());
        }
    }

    pub(crate) fn close(&mut self, engine: &mut dyn BrowserEngine, tab: TabId) {
        self.pending.remove(&tab);
        self.last_used.remove(&tab);
        self.visible.remove(&tab);
        if self.live.remove(&tab) {
            // Hide before CEF destroys the browser; otherwise its NSView can
            // outlive the close and keep painting over the next tab.
            let _ = engine.set_visible(tab, false);
            let _ = engine.set_focus(tab, false);
            let _ = engine.close_browser(tab);
        }
        if self.active == Some(tab) {
            self.active = None;
        }
    }

    /// Creates the active tab's browser on first use. Returns true when a view
    /// was created, so the caller can hand focus to the page.
    #[allow(clippy::too_many_arguments)] // one argument per per-tab browser property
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
        self.touch(tab);
        self.bounds = Some(bounds);
        let pending = self
            .pending
            .remove(&tab)
            .unwrap_or_else(|| fallback_url.to_string());
        let url = if pending.is_empty() {
            "about:blank"
        } else {
            pending.as_str()
        };
        // A blank tab shows the GPUI new-tab page, which is painted above the
        // CEF sibling; showing the browser would cover it with about:blank's
        // backdrop. It is revealed on the first real navigation.
        let blank = url == "about:blank";
        if engine.set_visible(tab, !blank).is_ok() {
            if blank {
                self.visible.remove(&tab);
            } else {
                self.visible.insert(tab);
            }
        }
        let _ = engine.set_zoom_level(tab, zoom_level);
        let _ = engine.set_focus(tab, !editor_open && !blank);
        if let Err(error) = engine.navigate(tab, url) {
            tracing::warn!("navigation failed: {error}");
        }
        tracing::info!("tab {tab}: view attached; navigating to {url}");
        self.evict_over_limit(engine);
        true
    }

    /// Creates a view for a tab that is not the active one, then hides it.
    /// Background links (Min's `openInBackground`) need a real browser or their
    /// queued URL would never load. Unlike `ensure` this never touches focus or
    /// visibility state of the active tab.
    pub(crate) fn prepare_hidden(
        &mut self,
        engine: &mut dyn BrowserEngine,
        parent: ParentView,
        bounds: ViewRect,
        private: bool,
        zoom_level: f64,
        tab: TabId,
    ) -> bool {
        if self.live.contains(&tab) || self.active == Some(tab) {
            return false;
        }
        match engine.create_browser(tab, parent, bounds, private) {
            Ok(()) => {}
            Err(BrowserError::NotInitialized) => return false,
            Err(error) => {
                tracing::warn!("tab {tab}: background browser creation failed: {error}");
                return false;
            }
        }
        self.live.insert(tab);
        self.touch(tab);
        self.bounds = Some(bounds);
        let _ = engine.set_visible(tab, false);
        self.visible.remove(&tab);
        let _ = engine.set_focus(tab, false);
        let _ = engine.set_zoom_level(tab, zoom_level);
        let url = self.pending.remove(&tab).unwrap_or_default();
        if !url.is_empty() {
            if let Err(error) = engine.navigate(tab, &url) {
                tracing::warn!("tab {tab}: background navigation failed: {error}");
            } else {
                tracing::info!("tab {tab}: background view attached; loading {url}");
            }
        }
        self.evict_over_limit(engine);
        true
    }

    /// Tabs with a queued URL but no browser yet, oldest first.
    pub(crate) fn queued_tabs(&self) -> Vec<TabId> {
        self.pending.keys().copied().collect()
    }

    /// Forces the next `resize_if_changed` to reapply the host size, e.g. after
    /// the display's scale factor changed without a window-size change.
    pub(crate) fn invalidate_bounds(&mut self) {
        self.bounds = None;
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

    /// A blank tab must not show its browser: the visible CEF sibling would
    /// cover the GPUI new-tab page with about:blank's black backdrop, which is
    /// what made a fresh window look empty.
    #[test]
    fn blank_tab_keeps_its_view_hidden_until_it_navigates() {
        let mut engine = MockBrowserEngine::default();
        let mut views = ViewRuntime::default();

        views.activate(&mut engine, 1);
        assert!(!views.is_visible(1));
        ensure(&mut views, &mut engine, "about:blank");

        assert_eq!(
            engine.is_visible(1),
            Some(false),
            "a blank tab leaves the page area to the new-tab page"
        );

        views.navigate(&mut engine, 1, "https://example.com");
        assert_eq!(engine.is_visible(1), Some(true), "the page shows up");
        assert_eq!(engine.navigation_count(1), 2);
    }

    #[test]
    fn activate_hides_every_other_live_view() {
        let mut engine = MockBrowserEngine::default();
        let mut views = ViewRuntime::with_limit(10);

        for tab in 1..=3 {
            views.activate(&mut engine, tab);
            ensure(&mut views, &mut engine, "https://x.example");
        }
        views.activate(&mut engine, 1);

        assert_eq!(engine.is_visible(1), Some(true));
        assert_eq!(engine.is_visible(2), Some(false));
        assert_eq!(engine.is_visible(3), Some(false));
        assert!(views.is_visible(1));
        assert!(!views.is_visible(2));
        assert!(!views.is_visible(3));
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

    /// A background link (Min's `openInBackground`) must load without stealing
    /// the selection or the visible view.
    #[test]
    fn background_tab_loads_hidden_without_stealing_the_selection() {
        let mut engine = MockBrowserEngine::default();
        let mut views = ViewRuntime::default();

        views.activate(&mut engine, 1);
        ensure(&mut views, &mut engine, "https://active.example");

        // Queued while tab 2 has no browser: nothing loads yet.
        views.navigate(&mut engine, 2, "https://background.example");
        assert_eq!(views.queued_tabs(), vec![2]);

        let created = views.prepare_hidden(
            &mut engine,
            ParentView::NONE,
            ViewRect::default(),
            false,
            0.0,
            2,
        );

        assert!(created, "the background tab needs a real browser");
        assert_eq!(engine.navigation_count(2), 1, "the queued URL must load");
        assert_eq!(engine.is_visible(2), Some(false), "it stays hidden");
        assert_eq!(engine.is_visible(1), Some(true));
        assert_eq!(views.active(), Some(1), "the active tab must not change");
        assert!(views.queued_tabs().is_empty());
    }

    #[test]
    fn background_prepare_skips_the_active_tab() {
        let mut engine = MockBrowserEngine::default();
        let mut views = ViewRuntime::default();
        views.activate(&mut engine, 1);
        ensure(&mut views, &mut engine, "https://active.example");

        assert!(!views.prepare_hidden(
            &mut engine,
            ParentView::NONE,
            ViewRect::default(),
            false,
            0.0,
            1,
        ));
        assert_eq!(engine.navigation_count(1), 1);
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
    fn closes_least_recently_used_views_over_the_limit() {
        let mut engine = MockBrowserEngine::default();
        let mut views = ViewRuntime::with_limit(2);

        for tab in 1..=3 {
            views.activate(&mut engine, tab);
            ensure(&mut views, &mut engine, "https://x.example");
        }
        // Tab 1 was the least recently used inactive view.
        assert_eq!(engine.is_visible(1), None);
        assert_eq!(engine.is_visible(3), Some(true));

        views.activate(&mut engine, 1);
        ensure(&mut views, &mut engine, "https://x.example");
        assert_eq!(engine.navigation_count(1), 1, "evicted view reloads once");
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
