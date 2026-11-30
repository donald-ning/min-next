//! Tab navigation, wheel-close and closed-tab restore.

use crate::Shell;
use crate::types::*;
use gpui_kit::{Context, ScrollEvent, Window};

impl Shell {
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
