//! History navigation, reload, bookmarks and engine event apply.

use crate::Shell;
use crate::types::*;
use browser_engine::{BrowserEvent, TabId};
use gpui_kit::Context;

impl Shell {
    pub(crate) fn go_back(&mut self, cx: &mut Context<Self>) {
        self.close_find(cx);
        self.set_page_focus(true);
        let tab = self.active_tab().id;
        self.commands.push(Command::Back { tab });
        cx.notify();
    }

    pub(crate) fn go_forward(&mut self, cx: &mut Context<Self>) {
        self.close_find(cx);
        self.set_page_focus(true);
        let tab = self.active_tab().id;
        self.commands.push(Command::Forward { tab });
        cx.notify();
    }

    pub(crate) fn toggle_bookmark(&mut self, cx: &mut Context<Self>) {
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
                if let Err(error) = storage.add_bookmark(&url, &title, &[]) {
                    tracing::debug!("bookmark add: {error}");
                }
            }
            Err(error) => tracing::debug!("bookmark check: {error}"),
        }
        self.invalidate_places();
        cx.notify();
    }

    pub(crate) fn reload(&mut self, cx: &mut Context<Self>) {
        self.close_find(cx);
        self.set_page_focus(true);
        let index = self.active_index();
        let tab = self.tabs()[index].id;
        let crashed = self.tabs()[index].crashed;
        let url = self.tabs()[index].url.clone();
        self.task_mut().tabs[index].begin_navigation();
        // A terminated renderer cannot service `reload`; loading the known URL
        // is what actually restores the page.
        let command = if crashed && url.starts_with("http") {
            Command::Navigate { tab, url }
        } else {
            Command::Reload { tab }
        };
        self.commands.push(command);
        cx.notify();
    }

    fn mark_crashed(&mut self, tab_id: TabId, status: &str) {
        for task in &mut self.tasks {
            if let Some(tab) = task.tabs.iter_mut().find(|tab| tab.id == tab_id) {
                tab.is_loading = false;
                tab.crashed = true;
                tab.load_error = None;
                tab.title = "Page crashed".into();
                tracing::warn!("tab {tab_id}: renderer terminated ({status})");
                return;
            }
        }
    }

    fn mark_load_failed(&mut self, tab_id: TabId, message: &str) {
        for task in &mut self.tasks {
            if let Some(tab) = task.tabs.iter_mut().find(|tab| tab.id == tab_id) {
                tab.note_load_failed(message.to_string());
                tracing::warn!("tab {tab_id}: load failed: {message}");
                return;
            }
        }
    }

    pub(crate) fn reload_ignoring_cache(&mut self, cx: &mut Context<Self>) {
        self.close_find(cx);
        self.set_page_focus(true);
        let index = self.active_index();
        let tab = self.tabs()[index].id;
        self.task_mut().tabs[index].begin_navigation();
        self.commands.push(Command::ReloadIgnoringCache { tab });
        cx.notify();
    }

    pub(crate) fn apply(&mut self, event: BrowserEvent) {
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
            BrowserEvent::LoadFailed { tab_id, message } => {
                self.mark_load_failed(tab_id, &message);
                return;
            }
            BrowserEvent::Download(event) => {
                self.apply_download(event);
                return;
            }
            BrowserEvent::PasswordMessage { .. } => return,
            BrowserEvent::HostShortcut { .. } => return,
            BrowserEvent::FaviconUrls { .. } => return,
            BrowserEvent::RenderProcessTerminated { tab_id, status } => {
                self.mark_crashed(tab_id, &status);
                return;
            }
            // Handled by the pump, which has the window: it opens a tab.
            BrowserEvent::WindowOpen { .. } => return,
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
            if state.is_loading {
                tab.crashed = false;
                tab.load_error = None;
            }
        } else {
            tab.finish_navigation();
            self.reader_tabs.remove(&tab_id);
            if !tab.private
                && self.record_history
                && let Some(storage) = &self.storage
                && let Err(error) = storage.record_visit(&tab.url, &tab.title)
            {
                tracing::debug!("history: {error}");
            }
            self.invalidate_places();
        }
    }
}
