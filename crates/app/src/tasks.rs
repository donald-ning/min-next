//! Min-style task groups: create, switch, rename, collapse, delete.

use crate::Shell;
use crate::suggestions::BangCommand;
use crate::types::*;
use gpui_kit::{Context, Window};

/// Parsed `!task` / `!movetotask` state: command, matching tasks (task index,
/// name), whether the panel offers a create row, and the raw argument.
pub(crate) type TaskBangOptions = (BangCommand, Vec<(usize, String)>, bool, String);

impl Shell {
    pub(crate) fn new_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked_in_focus(cx) {
            return;
        }
        self.close_find(cx);
        let task_id = self.next_task_id;
        self.next_task_id += 1;
        let tab_id = self.next_tab_id;
        self.next_tab_id += 1;
        let name = format!("Task {}", self.tasks.len() + 1);
        let position = (self.selected + 1).min(self.tasks.len());
        self.tasks
            .insert(position, Task::new(task_id, name, TabInfo::new(tab_id, "")));
        self.selected = position;
        self.commands.push(Command::Activate { tab: tab_id });
        self.commands.push(Command::Navigate {
            tab: tab_id,
            url: "about:blank".into(),
        });
        self.refresh_top_sites();
        // Min `addTaskFromMenu`: show the new task in the overlay for 600 ms,
        // then fall through to the address editor.
        self.overlay = true;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(
                    crate::min_rules::TASK_HINT_MS,
                ))
                .await;
            let _ = this.update_in(cx, |shell, window, cx| shell.finish_new_task(window, cx));
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn finish_new_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        tracing::info!("task: 600 ms hint elapsed, opening the editor");
        self.overlay = false;
        self.mode = Mode::Search;
        self.query.clear();
        self.set_page_focus(false);
        self.set_input(window, cx, "");
        self.input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    /// Min `shift+option+mod+N`: select the Nth non-collapsed task.
    pub(crate) fn select_task_number(
        &mut self,
        number: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.blocked_in_focus(cx) {
            return;
        }
        let collapsed: Vec<bool> = self.tasks.iter().map(|task| task.collapsed).collect();
        if let Some(index) = crate::min_rules::task_number_index(&collapsed, number) {
            self.select_task(index, window, cx);
        }
    }

    /// Switches tasks like Min's `switchToTask`; every tab keeps its CEF view.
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
            self.selected = index;
            let now = now_epoch();
            let active_index = self.active_index();
            self.task_mut().tabs[active_index].last_activity = now;
            let active = self.active_tab().id;
            self.commands.push(Command::Activate { tab: active });
            let url = self.active_tab().url.clone();
            if url.is_empty() || url == "about:blank" {
                self.refresh_top_sites();
            }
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
        // Live views of a removed task outlive their tab list otherwise.
        for tab in &removed.tabs {
            self.commands.push(Command::Close { tab: tab.id });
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
            self.commands.push(Command::Activate { tab: tab_id });
            self.set_page_focus(false);
            self.set_input(window, cx, "");
            self.input.update(cx, |state, cx| state.focus(window, cx));
            self.mode = Mode::Search;
        } else if was_selected {
            self.selected = index.min(self.tasks.len() - 1);
            let active = self.active_tab().id;
            self.commands.push(Command::Activate { tab: active });
            let url = self.active_tab().url.clone();
            if url.is_empty() || url == "about:blank" {
                self.refresh_top_sites();
            }
            self.set_input(window, cx, &url);
        } else if index < self.selected {
            self.selected -= 1;
        }
        cx.notify();
    }

    /// Runs an argument-taking command bang from Min's `customBangs.js`
    /// (`!task`, `!movetotask`, `!closetask`, `!nametask`).
    pub(crate) fn run_arg_bang(
        &mut self,
        command: BangCommand,
        arg: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            BangCommand::SwitchTask => self.switch_task_arg(arg, window, cx),
            BangCommand::MoveToTask => self.move_to_task_arg(arg, window, cx),
            BangCommand::CloseTask => self.close_task_arg(arg, window, cx),
            BangCommand::NameTask => self.name_task_arg(arg, cx),
            BangCommand::AddBookmark => {
                self.add_bookmark_with_tags(&crate::suggestions::parse_tags(arg), cx)
            }
            other => self.run_bang_command(other, window, cx),
        }
    }

    /// Min's `getTaskByNameOrNumber` / `searchAndSortTasks`: a 1-based number,
    /// then an exact name, then a case-insensitive substring.
    fn task_index_by_arg(&self, arg: &str, exclude_current: bool) -> Option<usize> {
        let needle = arg.trim().to_lowercase();
        if needle.is_empty() {
            return None;
        }
        let allowed = |index: usize| !exclude_current || index != self.selected;
        if let Ok(number) = needle.parse::<usize>()
            && (1..=self.tasks.len()).contains(&number)
            && allowed(number - 1)
        {
            return Some(number - 1);
        }
        if let Some((index, _)) = self.tasks.iter().enumerate().find(|(index, task)| {
            allowed(*index) && !task.name.is_empty() && task.name.to_lowercase() == needle
        }) {
            return Some(index);
        }
        self.tasks
            .iter()
            .enumerate()
            .find(|(index, task)| allowed(*index) && task.name.to_lowercase().contains(&needle))
            .map(|(index, _)| index)
    }

    /// Parsed `!task` / `!movetotask` state for the panel and the keyboard.
    pub(crate) fn task_bang_options(&self) -> Option<TaskBangOptions> {
        let text = self.query.trim_start();
        let (phrase, rest) = match text.split_once(char::is_whitespace) {
            Some((phrase, rest)) => (phrase, rest.trim()),
            None => (text, ""),
        };
        let command = match phrase {
            "!task" => BangCommand::SwitchTask,
            "!movetotask" => BangCommand::MoveToTask,
            _ => return None,
        };
        let rows = self.matching_tasks(rest);
        let create = command == BangCommand::MoveToTask && !rest.is_empty() && rows.is_empty();
        if rows.is_empty() && !create {
            return None;
        }
        Some((command, rows, create, rest.to_string()))
    }

    /// Tasks listed by `!task` / `!movetotask` argument suggestions, excluding
    /// the current task (Min's `searchAndSortTasks`).
    pub(crate) fn matching_tasks(&self, arg: &str) -> Vec<(usize, String)> {
        let needle = arg.trim().to_lowercase();
        let number = needle.parse::<usize>().ok();
        self.tasks
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != self.selected)
            .filter(|(index, task)| {
                needle.is_empty()
                    || task.name.to_lowercase().contains(&needle)
                    || number == Some(index + 1)
            })
            .map(|(index, task)| (index, task.name.clone()))
            .take(8)
            .collect()
    }

    fn switch_task_arg(&mut self, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked_in_focus(cx) {
            return;
        }
        if arg.trim().is_empty() {
            if !self.overlay {
                self.toggle_overlay(window, cx);
            }
            return;
        }
        if let Some(index) = self.task_index_by_arg(arg, true) {
            tracing::debug!("tasks: switch to {index} ({})", self.tasks[index].name);
            self.select_task(index, window, cx);
        }
    }

    fn move_to_task_arg(&mut self, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked_in_focus(cx) {
            return;
        }
        match self.task_index_by_arg(arg, true) {
            Some(index) => self.move_tab_to_task(index, window, cx),
            None => self.move_active_tab_to_new_task(arg, window, cx),
        }
    }

    fn close_task_arg(&mut self, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.blocked_in_focus(cx) {
            return;
        }
        let index = if arg.trim().is_empty() {
            Some(self.selected)
        } else {
            self.task_index_by_arg(arg, false)
        };
        if let Some(index) = index {
            self.delete_task(index, window, cx);
        }
    }

    fn name_task_arg(&mut self, arg: &str, cx: &mut Context<Self>) {
        if self.blocked_in_focus(cx) {
            return;
        }
        let name = arg.trim();
        if name.is_empty() {
            return;
        }
        let index = self.selected;
        if let Some(task) = self.tasks.get_mut(index) {
            task.name = name.to_string();
            tracing::debug!("tasks: renamed {index} ({name})");
            cx.notify();
        }
    }

    /// Moves the active tab into an existing task and selects it (Min's
    /// `moveToTaskCommand`). The CEF view stays attached to the same tab, so
    /// only the visible task changes.
    pub(crate) fn move_tab_to_task(
        &mut self,
        target: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if target >= self.tasks.len() || target == self.selected {
            return;
        }
        let from = self.selected;
        let from_index = self.tasks[from].active;
        let moved = self.tasks[from].tabs.remove(from_index);
        let source = &mut self.tasks[from];
        if source.tabs.is_empty() {
            let id = self.next_tab_id;
            self.next_tab_id += 1;
            source.tabs.push(TabInfo::new(id, ""));
            source.active = 0;
        } else {
            source.active = source.active.min(source.tabs.len() - 1);
        }
        let destination = &mut self.tasks[target];
        destination.tabs.push(moved);
        destination.active = destination.tabs.len() - 1;
        let url = destination.tabs[destination.active].url.clone();

        self.selected = target;
        if self.active_tab_is_blank() {
            self.refresh_top_sites();
        }
        self.mode = Mode::Tabs;
        self.overlay = false;
        self.query.clear();
        tracing::debug!("tasks: move tab to {target} ({})", self.tasks[target].name);
        self.set_input(window, cx, &url);
        cx.notify();
    }

    /// `!movetotask` with no matching task creates one after the current task
    /// and moves the active tab into it (Min names it with the typed text).
    pub(crate) fn move_active_tab_to_new_task(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from = self.selected;
        let from_index = self.tasks[from].active;
        let moved = self.tasks[from].tabs.remove(from_index);
        let source = &mut self.tasks[from];
        if source.tabs.is_empty() {
            let id = self.next_tab_id;
            self.next_tab_id += 1;
            source.tabs.push(TabInfo::new(id, ""));
            source.active = 0;
        } else {
            source.active = source.active.min(source.tabs.len() - 1);
        }

        let name = name.trim();
        let name = if name.is_empty() {
            format!("Task {}", self.tasks.len() + 1)
        } else {
            name.to_string()
        };
        let task_id = self.next_task_id;
        self.next_task_id += 1;
        let position = (from + 1).min(self.tasks.len());
        self.tasks.insert(position, Task::new(task_id, name, moved));
        self.tasks[position].active = 0;
        let url = self.tasks[position].tabs[0].url.clone();

        self.selected = position;
        if self.active_tab_is_blank() {
            self.refresh_top_sites();
        }
        self.mode = Mode::Tabs;
        self.overlay = false;
        self.query.clear();
        tracing::debug!(
            "tasks: move tab to new task {position} ({})",
            self.tasks[position].name
        );
        self.set_input(window, cx, &url);
        cx.notify();
    }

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
