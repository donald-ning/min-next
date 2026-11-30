//! Tab lifecycle, switching, reordering and wheel-close.

use crate::Shell;
use crate::types::*;
use browser_engine::WindowOpenDisposition;
use gpui_kit::{ClipboardItem, Context, ScrollEvent, Window};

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

    pub(crate) fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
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

    /// Reorder tabs (Min dragula drop handler): keeps the active tab selected.
    pub(crate) fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let task = self.task_mut();
        if from >= task.tabs.len() || to >= task.tabs.len() || from == to {
            return;
        }
        let active_id = task.tabs[task.active].id;
        let tab = task.tabs.remove(from);
        task.tabs.insert(to, tab);
        task.active = task
            .tabs
            .iter()
            .position(|tab| tab.id == active_id)
            .unwrap_or(0);
        cx.notify();
    }

    pub(crate) fn move_tab_left(&mut self, cx: &mut Context<Self>) {
        let active = self.active_index();
        if active > 0 {
            self.move_tab(active, active - 1, cx);
        }
    }

    /// Moves a tab from one task to another (Min drag-between-task containers).
    /// The tab is appended to the destination; an emptied source keeps a new tab.
    pub(crate) fn move_tab_across(
        &mut self,
        from_task_id: TaskId,
        from_index: usize,
        to_task_id: TaskId,
        to_index: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        if from_task_id == to_task_id {
            if let Some(target) = to_index {
                self.move_tab(
                    from_index,
                    target.min(self.tabs().len().saturating_sub(1)),
                    cx,
                );
            }
            return;
        }
        let Some(from_pos) = self.tasks.iter().position(|task| task.id == from_task_id) else {
            return;
        };
        let Some(to_pos) = self.tasks.iter().position(|task| task.id == to_task_id) else {
            return;
        };
        if from_index >= self.tasks[from_pos].tabs.len() {
            return;
        }
        let was_selected = from_pos == self.selected;
        let old_active = self.tasks[from_pos].active;
        let tab = self.tasks[from_pos].tabs.remove(from_index);

        let source = &mut self.tasks[from_pos];
        if source.tabs.is_empty() {
            let id = self.next_tab_id;
            self.next_tab_id += 1;
            source.tabs.push(TabInfo::new(id, ""));
            source.active = 0;
        } else if from_index < source.active {
            source.active -= 1;
        } else if source.active >= source.tabs.len() {
            source.active = source.tabs.len() - 1;
        }

        let destination = &mut self.tasks[to_pos];
        let insert_at = to_index
            .map(|index| index.min(destination.tabs.len()))
            .unwrap_or(destination.tabs.len());
        destination.tabs.insert(insert_at, tab);
        // Min's overlay flashes the receiving task for 600 ms after a drop.
        self.tasks[to_pos].drop_hint = Some(std::time::Instant::now());
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(
                    crate::min_rules::TASK_HINT_MS,
                ))
                .await;
            let _ = this.update(cx, |shell, cx| {
                if let Some(task) = shell.tasks.iter_mut().find(|task| task.id == to_task_id) {
                    task.drop_hint = None;
                }
                cx.notify();
            });
        })
        .detach();

        if was_selected && from_index == old_active {
            // The moved tab keeps its live view; only the source task's
            // selection changes.
            let source = &self.tasks[from_pos];
            let new_active = source.tabs[source.active].id;
            self.commands.push(Command::Activate { tab: new_active });
        }
        cx.notify();
    }

    pub(crate) fn move_tab_right(&mut self, cx: &mut Context<Self>) {
        let active = self.active_index();
        if active + 1 < self.tabs().len() {
            self.move_tab(active, active + 1, cx);
        }
    }

    /// Min closes a tab when its wheel scrolls down past ~65 px (no modifiers,
    /// 900 ms debounce) — `js/navbar/tabBar.js`.
    pub(crate) fn maybe_wheel_close(
        &mut self,
        index: usize,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scrolled = match event.delta {
            gpui_kit::ScrollDelta::Pixels(delta) => {
                let y: f32 = delta.y.into();
                y > 65.
            }
            gpui_kit::ScrollDelta::Lines(delta) => delta.y > 3.,
        };
        if !scrolled
            || event.modifiers.alt
            || event.modifiers.control
            || event.modifiers.platform
            || event.modifiers.shift
        {
            return;
        }
        let now = std::time::Instant::now();
        if let Some(last) = self.last_wheel_close
            && now.duration_since(last).as_millis() < 900
        {
            return;
        }
        self.last_wheel_close = Some(now);
        self.close_tab(index, window, cx);
    }

    pub(crate) fn next_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.tabs().len();
        if count > 1 {
            let next = (self.active_index() + 1) % count;
            self.activate(next, window, cx);
        }
    }

    pub(crate) fn prev_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.tabs().len();
        if count > 1 {
            let prev = (self.active_index() + count - 1) % count;
            self.activate(prev, window, cx);
        }
    }

    pub(crate) fn select_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.activate(0, window, cx);
    }

    pub(crate) fn select_last(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.tabs().len().saturating_sub(1);
        self.activate(last, window, cx);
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

    /// Min's restoreTab: pop the closed-tab history and reopen it inactive-free.
    pub(crate) fn restore_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked_in_focus(cx) {
            return;
        }
        let Some((url, title)) = self.task_mut().closed.pop() else {
            return;
        };
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let mut tab = TabInfo::new(id, &url);
        if !title.is_empty() {
            tab.title = title;
        }
        let task = self.task_mut();
        task.tabs.push(tab);
        task.active = task.tabs.len() - 1;
        self.commands.push(Command::Activate { tab: id });
        self.commands.push(Command::Navigate {
            tab: id,
            url: url.clone(),
        });
        self.mode = Mode::Tabs;
        self.query.clear();
        self.set_input(window, cx, &url);
        cx.notify();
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
