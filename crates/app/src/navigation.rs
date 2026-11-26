//! History navigation, reload, bookmarks and engine event apply.

use crate::Shell;
use crate::types::*;
use browser_engine::BrowserEvent;
use gpui_kit::Context;

impl Shell {
    pub(crate) fn go_back(&mut self, cx: &mut Context<Self>) {
        self.close_find(cx);
        self.set_page_focus(true);
        let tab = self.active_tab().id;
        self.commands.borrow_mut().push(Command::Back { tab });
        cx.notify();
    }

    pub(crate) fn go_forward(&mut self, cx: &mut Context<Self>) {
        self.close_find(cx);
        self.set_page_focus(true);
        let tab = self.active_tab().id;
        self.commands.borrow_mut().push(Command::Forward { tab });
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
        cx.notify();
    }

    pub(crate) fn reload(&mut self, cx: &mut Context<Self>) {
        self.close_find(cx);
        self.set_page_focus(true);
        let index = self.active_index();
        let tab = self.tabs()[index].id;
        self.task_mut().tabs[index].is_loading = true;
        self.commands.borrow_mut().push(Command::Reload { tab });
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
            BrowserEvent::LoadFailed { .. } => return,
            BrowserEvent::Download(event) => {
                self.apply_download(event);
                return;
            }
            BrowserEvent::CustomUrl { .. } => return,
            BrowserEvent::HostShortcut { .. } => return,
            BrowserEvent::FaviconUrls { .. } => return,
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
        } else {
            tab.is_loading = false;
            self.reader_tabs.remove(&tab_id);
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
