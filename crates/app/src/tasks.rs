//! Min-style task groups: create, switch, rename, collapse, delete.

use crate::Shell;
use crate::types::*;
use gpui_kit::{Context, Window};

impl Shell {
    pub(crate) fn new_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked_in_focus(cx) {
            return;
        }
        self.close_find(cx);
        let previous = self.active_tab().id;
        let task_id = self.next_task_id;
        self.next_task_id += 1;
        let tab_id = self.next_tab_id;
        self.next_tab_id += 1;
        let name = format!("Task {}", self.tasks.len() + 1);
        self.tasks
            .push(Task::new(task_id, name, TabInfo::new(tab_id, "")));
        self.selected = self.tasks.len() - 1;
        self.commands
            .borrow_mut()
            .push(Command::Close { tab: previous });
        self.commands
            .borrow_mut()
            .push(Command::Activate { tab: tab_id });
        self.commands.borrow_mut().push(Command::Navigate {
            tab: tab_id,
            url: "about:blank".into(),
        });
        self.overlay = false;
        self.mode = Mode::Search;
        self.query.clear();
        self.set_page_focus(false);
        self.set_input(window, cx, "");
        self.input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    /// Switches tasks like Min's `switchToTask`, keeping one live CEF view.

    pub(crate) fn select_task(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index >= self.tasks.len() {
            return;
        }
        self.close_find(cx);
        if index != self.selected {
            let previous = self.active_tab().id;
            self.selected = index;
            let active = self.active_tab().id;
            self.commands
                .borrow_mut()
                .push(Command::Close { tab: previous });
            self.commands
                .borrow_mut()
                .push(Command::Activate { tab: active });
            let url = self.active_tab().url.clone();
            let target = if url.is_empty() {
                "about:blank".to_string()
            } else {
                url.clone()
            };
            self.commands.borrow_mut().push(Command::Navigate {
                tab: active,
                url: target,
            });
            self.set_input(window, cx, &url);
        }
        self.mode = Mode::Tabs;
        self.overlay = false;
        self.query.clear();
        cx.notify();
    }

    pub(crate) fn next_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked_in_focus(cx) {
            return;
        }
        if self.tasks.len() > 1 {
            let next = (self.selected + 1) % self.tasks.len();
            self.select_task(next, window, cx);
        }
    }

    pub(crate) fn prev_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked_in_focus(cx) {
            return;
        }
        if self.tasks.len() > 1 {
            let prev = (self.selected + self.tasks.len() - 1) % self.tasks.len();
            self.select_task(prev, window, cx);
        }
    }

    pub(crate) fn delete_task(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.blocked_in_focus(cx) {
            return;
        }
        if index >= self.tasks.len() {
            return;
        }
        let was_selected = index == self.selected;
        let removed = self.tasks.remove(index);
        if was_selected {
            self.commands.borrow_mut().push(Command::Close {
                tab: removed.tabs[removed.active].id,
            });
        }
        if self.tasks.is_empty() {
            let tab_id = self.next_tab_id;
            self.next_tab_id += 1;
            let task_id = self.next_task_id;
            self.next_task_id += 1;
            self.tasks.push(Task::new(
                task_id,
                "Task 1".into(),
                TabInfo::new(tab_id, ""),
            ));
            self.selected = 0;
            self.commands
                .borrow_mut()
                .push(Command::Activate { tab: tab_id });
            self.commands.borrow_mut().push(Command::Navigate {
                tab: tab_id,
                url: "about:blank".into(),
            });
            self.set_input(window, cx, "");
            self.mode = Mode::Search;
        } else if was_selected {
            self.selected = index.min(self.tasks.len() - 1);
            let active = self.active_tab().id;
            self.commands
                .borrow_mut()
                .push(Command::Activate { tab: active });
            let url = self.active_tab().url.clone();
            let target = if url.is_empty() {
                "about:blank".to_string()
            } else {
                url.clone()
            };
            self.commands.borrow_mut().push(Command::Navigate {
                tab: active,
                url: target,
            });
            self.set_input(window, cx, &url);
        } else if index < self.selected {
            self.selected -= 1;
        }
        cx.notify();
    }

    /// Min's `focusMode.warn()`: focus mode blocks actions that create tabs or
    /// switch tasks. Returns true when the action was blocked.

    pub(crate) fn toggle_collapse(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(task) = self.tasks.get_mut(index) {
            task.collapsed = !task.collapsed;
            cx.notify();
        }
    }

    pub(crate) fn start_rename(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(task) = self.tasks.get(index) else {
            return;
        };
        let name = task.name.clone();
        self.renaming = Some(index);
        self.rename_input.update(cx, |state, cx| {
            state.set_value(name, window, cx);
            state.focus(window, cx);
            state.select_all(window, cx);
        });
        cx.notify();
    }

    pub(crate) fn commit_rename(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.renaming.take() {
            let value = self.rename_input.read(cx).value().to_string();
            let value = value.trim();
            if !value.is_empty()
                && let Some(task) = self.tasks.get_mut(index)
            {
                task.name = value.to_string();
            }
        }
        cx.notify();
    }

    pub(crate) fn toggle_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.overlay && self.blocked_in_focus(cx) {
            return;
        }
        if !self.overlay {
            self.close_find(cx);
        }
        self.overlay = !self.overlay;
        self.set_page_focus(!self.overlay);
        self.renaming = None;
        self.task_query.clear();
        self.task_search
            .update(cx, |state, cx| state.set_value("", window, cx));
        if self.overlay {
            self.mode = Mode::Tabs;
            self.query.clear();
            self.task_search
                .update(cx, |state, cx| state.focus(window, cx));
        }
        cx.notify();
    }
}
