//! Tab reordering within and across tasks.

use crate::Shell;
use crate::types::*;
use gpui_kit::Context;

impl Shell {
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
}
