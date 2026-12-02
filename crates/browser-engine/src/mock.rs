//! In-memory browser engine used by tests and UI wiring.

use crate::*;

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
        // Validate first: a rejected navigation must not bump the probe count.
        let state = self.update(tab_id, |state| {
            state.url = url.to_owned();
            state.title = url.to_owned();
            state.is_loading = true;
        })?;
        self.navigations
            .entry(tab_id)
            .and_modify(|count| *count += 1)
            .or_insert(1);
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
