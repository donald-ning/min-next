//! Tab lifecycle, switching, reordering and wheel-close.

use crate::Shell;
use crate::types::*;
use browser_engine::TabId;
use browser_engine::WindowOpenDisposition;
use gpui_kit::{ClipboardItem, Context, Window};

impl Shell {
    pub(crate) fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.new_tab_with(false, window, cx);
    }

    pub(crate) fn new_private_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.new_tab_with(true, window, cx);
    }

    pub(crate) fn new_tab_with(
        &mut self,
        private: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tab(private, None, true, window, cx);
    }

    /// Opens a tab, optionally already navigating to `url` (Min's `tabs.add`).
    /// A blank tab enters edit mode; one opened with a URL does not.
    pub(crate) fn open_tab(
        &mut self,
        private: bool,
        url: Option<&str>,
        focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.blocked_in_focus(cx) {
            return;
        }
        self.close_find(cx);
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let mut tab = TabInfo::new(id, url.unwrap_or(""));
        tab.private = private;
        if private {
            tab.title = "New Private Tab".into();
        }
        let (insert_at, replaced) = {
            let task = self.task_mut();
            let selected = task.active;
            let len_before = task.tabs.len();
            let replace = task.tabs.get(selected).is_some_and(|current| {
                crate::min_rules::replaces_blank(
                    &current.url,
                    current.private,
                    url,
                    private,
                    !focus,
                )
            });
            let replaced = if replace {
                let current = task.tabs.remove(selected);
                task.active =
                    crate::min_rules::selected_after_close(selected, selected, len_before);
                Some(current.id)
            } else {
                None
            };
            let insert_at = crate::min_rules::insert_after(task.active, task.tabs.len());
            task.tabs.insert(insert_at, tab);
            if focus {
                task.active = insert_at;
            }
            (insert_at, replaced)
        };
        if let Some(old) = replaced {
            self.commands.push(Command::Close { tab: old });
        }
        if focus {
            self.commands.push(Command::Activate { tab: id });
        }
        // A blank tab shows the new-tab page; navigating it to about:blank
        // would abort whatever the view is already loading.
        if let Some(url) = url {
            self.commands.push(Command::Navigate {
                tab: id,
                url: url.to_string(),
            });
        }
        if !focus {
            cx.notify();
            return;
        }
        debug_assert_eq!(self.active_index(), insert_at);
        self.set_page_focus(false);
        if url.is_some() {
            self.refresh_top_sites();
            self.mode = Mode::Tabs;
            self.query.clear();
            self.set_input(window, cx, url.unwrap_or_default());
            self.set_page_focus(true);
        } else {
            self.refresh_top_sites();
            self.mode = Mode::Search;
            self.query.clear();
            self.set_input(window, cx, "");
            self.input.update(cx, |state, cx| state.focus(window, cx));
        }
        cx.notify();
    }

    /// Min `duplicateTab`: copy the active tab beside it, no edit mode.
    pub(crate) fn duplicate_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked_in_focus(cx) {
            return;
        }
        let index = self.active_index();
        let (url, private) = {
            let tab = &self.tabs()[index];
            (tab.url.clone(), tab.private)
        };
        let url = (!url.is_empty() && url != "about:blank").then_some(url.as_str());
        self.open_tab(private, url, true, window, cx);
    }

    /// Min `closeAllTabs`: destroy every tab and open one blank tab.
    pub(crate) fn close_all_tabs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked_in_focus(cx) {
            return;
        }
        let ids: Vec<_> = self.tabs().iter().map(|tab| tab.id).collect();
        for id in ids {
            self.commands.push(Command::Close { tab: id });
        }
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let task = self.task_mut();
        task.tabs.clear();
        task.tabs.push(TabInfo::new(id, ""));
        task.active = 0;
        self.commands.push(Command::Activate { tab: id });
        self.mode = Mode::Search;
        self.query.clear();
        self.overlay = false;
        self.set_page_focus(false);
        self.set_input(window, cx, "");
        self.input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    /// Min `copyPageURL`.
    pub(crate) fn copy_page_url(&mut self, cx: &mut Context<Self>) {
        let url = self.active_tab().url.clone();
        if !url.is_empty() && url != "about:blank" {
            cx.write_to_clipboard(ClipboardItem::new_string(url));
        }
    }

    /// Min's `new-tab` view event (`js/browserUI.js`): a page asked for a
    /// window and the engine cancelled it, so the link opens as a tab in the
    /// current task. The private flag follows the requesting tab.
    pub(crate) fn open_link_in_tab(
        &mut self,
        source: browser_engine::TabId,
        url: &str,
        foreground_disposition: WindowOpenDisposition,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let private = self
            .tabs()
            .iter()
            .find(|tab| tab.id == source)
            .map(|tab| tab.private)
            .unwrap_or(false);
        let (foreground, private) = link_open_plan(foreground_disposition, private);
        tracing::debug!("tabs: open {url} from tab {source} (foreground {foreground})");
        self.open_tab(private, Some(url), foreground, window, cx);
    }

    pub(crate) fn activate(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.close_find(cx);
        if index >= self.tabs().len() {
            return;
        }
        if index != self.active_index() {
            let now = now_epoch();
            let task = self.task_mut();
            let previous = task.active;
            // Min `TabList.select` stamps both the outgoing and incoming tab.
            task.tabs[previous].last_activity = now;
            task.active = index;
            task.tabs[index].last_activity = now;
            let tab = task.tabs[index].id;
            self.commands.push(Command::Activate { tab });
        }
        let url = self.active_tab().url.clone();
        if url.is_empty() || url == "about:blank" {
            self.refresh_top_sites();
        }
        self.set_input(window, cx, &url);
        self.mode = Mode::Tabs;
        self.query.clear();
        self.set_page_focus(true);
        cx.notify();
    }

    /// Min `tabActivity.js`: refresh fade state every 7.5 s. Only notify when
    /// a tab actually crosses the 330 s boundary, so idle tabs do not repaint.
    pub(crate) fn tick_fade(&mut self, cx: &mut Context<Self>) {
        const REFRESH: std::time::Duration = std::time::Duration::from_millis(7500);
        if self.fade_tick.elapsed() < REFRESH {
            return;
        }
        self.fade_tick = std::time::Instant::now();
        let now = now_epoch();
        let active = self.active_index();
        let faded: Vec<browser_engine::TabId> = self
            .tabs()
            .iter()
            .enumerate()
            .filter(|(index, tab)| {
                crate::min_rules::tab_faded(*index == active, tab.last_activity, now)
            })
            .map(|(_, tab)| tab.id)
            .collect();
        if faded != self.faded_tabs {
            self.faded_tabs = faded;
            cx.notify();
        }
    }

    /// Min's zoomIn/zoomOut (`webviewGestures.js`): ±0.2 within 0.5–3.0.
    pub(crate) fn zoom_tab(&mut self, delta: f64, cx: &mut Context<Self>) {
        let index = self.active_index();
        let tab = self.tabs()[index].id;
        let factor = zoom_step(self.task().tabs[index].zoom, delta);
        self.task_mut().tabs[index].zoom = factor;
        self.zoom_hint = Some((factor, std::time::Instant::now()));
        self.commands.push(Command::Zoom {
            tab,
            level: zoom_level(factor),
        });
        cx.notify();
    }

    pub(crate) fn reset_zoom(&mut self, cx: &mut Context<Self>) {
        let index = self.active_index();
        let tab = self.tabs()[index].id;
        self.task_mut().tabs[index].zoom = 1.0;
        self.zoom_hint = Some((1.0, std::time::Instant::now()));
        self.commands.push(Command::Zoom { tab, level: 0.0 });
        cx.notify();
    }

    /// Starts Min's 150 ms close animation; `finish_close_tab` removes the
    /// tab when it ends. The tab stays clickable (and guarded) meanwhile.
    pub(crate) fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs().get(index).map(|tab| tab.id) else {
            return;
        };
        if self.closing_tabs.iter().any(|closing| closing.id == tab) {
            return;
        }
        self.closing_tabs.push(ClosingTab::new(tab));
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(TAB_CLOSE_MS))
                .await;
            let _ = this.update_in(cx, |shell, window, cx| {
                shell.finish_close_tab(tab, window, cx)
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn finish_close_tab(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.closing_tabs.retain(|closing| closing.id != tab);
        tracing::debug!("tab {tab}: close animation finished");
        let location = self
            .tasks
            .iter()
            .enumerate()
            .find_map(|(task_index, task)| {
                task.tabs
                    .iter()
                    .position(|candidate| candidate.id == tab)
                    .map(|tab_index| (task_index, tab_index))
            });
        let Some((task_index, tab_index)) = location else {
            cx.notify();
            return;
        };
        if task_index == self.selected {
            self.remove_tab(tab_index, window, cx);
        } else {
            self.remove_tab_in_background_task(task_index, tab_index);
        }
        cx.notify();
    }

    /// Removes a tab whose task is not selected: no selection change, but the
    /// view closes and an emptied task disappears.
    fn remove_tab_in_background_task(&mut self, task_index: usize, tab_index: usize) {
        let removed = self.tasks[task_index].tabs.remove(tab_index);
        self.commands.push(Command::Close { tab: removed.id });
        let task = &mut self.tasks[task_index];
        task.active = task.active.min(task.tabs.len().saturating_sub(1));
        if task.tabs.is_empty() {
            self.tasks.remove(task_index);
            if task_index < self.selected {
                self.selected -= 1;
            }
        }
    }

    fn remove_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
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
        self.commands.push(Command::Close { tab });
        if self.tabs().is_empty() {
            if self.tasks.len() > 1 {
                self.tasks.remove(self.selected);
                self.selected = self.selected.min(self.tasks.len() - 1);
                let next = self.active_index();
                self.task_mut().tabs[next].last_activity = now_epoch();
                let active = self.task_mut().tabs[next].id;
                self.commands.push(Command::Activate { tab: active });
                let url = self.active_tab().url.clone();
                self.set_input(window, cx, &url);
                cx.notify();
            } else {
                self.new_tab(window, cx);
            }
            return;
        }
        let now = now_epoch();
        let task = self.task_mut();
        if index <= task.active {
            task.active = task.active.saturating_sub(1);
        }
        task.tabs[task.active].last_activity = now;
        let active = self.active_tab().id;
        self.commands.push(Command::Activate { tab: active });
        let url = self.active_tab().url.clone();
        self.set_input(window, cx, &url);
        cx.notify();
    }

    /// Clears the zoom hint once its 900 ms lifetime elapsed.
    pub(crate) fn expire_zoom_hint(&mut self, cx: &mut Context<Self>) {
        if let Some((_, shown)) = self.zoom_hint
            && !zoom_hint_active(shown, std::time::Instant::now())
        {
            self.zoom_hint = None;
            cx.notify();
        }
    }
}
/// Where a page-requested window opens. Min's `setWindowOpenHandler` sends
/// every link to the host as `new-tab` with
/// `openInForeground: !(disposition === 'background-tab')`, and the host
/// inherits the requesting tab's private session (`js/browserUI.js`).
pub(crate) fn link_open_plan(disposition: WindowOpenDisposition, private: bool) -> (bool, bool) {
    let foreground = !matches!(disposition, WindowOpenDisposition::BackgroundTab);
    (foreground, private)
}

#[cfg(test)]
mod tests {
    use super::link_open_plan;
    use browser_engine::WindowOpenDisposition;

    #[test]
    fn link_clicks_open_a_foreground_tab() {
        for disposition in [
            WindowOpenDisposition::NewForegroundTab,
            WindowOpenDisposition::NewWindow,
            WindowOpenDisposition::Other,
        ] {
            assert_eq!(
                link_open_plan(disposition, false),
                (true, false),
                "{disposition:?} should take the foreground"
            );
        }
    }

    #[test]
    fn background_requests_stay_in_the_background() {
        assert_eq!(
            link_open_plan(WindowOpenDisposition::BackgroundTab, false),
            (false, false)
        );
    }

    #[test]
    fn links_inherit_the_private_session() {
        assert_eq!(
            link_open_plan(WindowOpenDisposition::NewForegroundTab, true),
            (true, true)
        );
        assert_eq!(
            link_open_plan(WindowOpenDisposition::BackgroundTab, true),
            (false, true)
        );
    }
}
