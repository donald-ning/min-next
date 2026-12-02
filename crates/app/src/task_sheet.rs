//! Full-window task sheet overlay.

use crate::Shell;
use crate::chrome::icon_button;
use crate::types::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Sizable, Size};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, FontWeight, div, px, rgb};
use std::cell::RefCell;
use std::rc::Rc;

impl Shell {
    /// Min's task overlay (`js/taskOverlay/*`, `css/taskOverlay.css`): full-window
    /// white sheet listing tasks and their tabs, with a delete per task and a
    /// "New Task" sheet button.
    pub(crate) fn task_overlay(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.overlay {
            return None;
        }
        let needle = self.task_query.trim().to_lowercase();
        let renaming = self.renaming;
        let today_start = now_epoch().div_euclid(86_400) * 86_400;

        let mut sections: Vec<AnyElement> = Vec::new();
        for (task_index, task) in self.tasks.iter().enumerate() {
            let visible_tabs: Vec<(usize, &TabInfo)> = task
                .tabs
                .iter()
                .enumerate()
                .filter(|(_, tab)| {
                    needle.is_empty()
                        || format!("{} {}", tab.url, tab.title)
                            .to_lowercase()
                            .contains(&needle)
                })
                .collect();
            if !needle.is_empty() && visible_tabs.is_empty() {
                continue;
            }
            let chevron = if task.collapsed { "▸" } else { "▾" };
            let activities: Vec<i64> = task.tabs.iter().map(|tab| tab.last_activity).collect();
            let date = crate::min_rules::task_date_label(
                crate::min_rules::task_last_activity(&activities),
                today_start,
            );
            let titles: Vec<(i64, &str)> = task
                .tabs
                .iter()
                .map(|tab| (tab.last_activity, tab.title.as_str()))
                .collect();
            let last_title = crate::min_rules::last_tab_title(&titles);

            let flashing = task.drop_hint.is_some_and(|shown| {
                crate::min_rules::task_hint_active(shown, std::time::Instant::now())
            });
            let mut header = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(44.))
                .px(px(12.))
                .when(flashing, |this| {
                    this.bg(rgb(selection_bg())).rounded(px(6.))
                })
                .child(
                    div()
                        .id(("task-collapse", task_index))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(24.))
                        .rounded(px(5.))
                        .text_size(px(13.))
                        .text_color(rgb(text_dim()))
                        .hover(|style| style.bg(rgb(hover_bg())))
                        .on_click(cx.listener(move |shell, _, _window, cx| {
                            shell.toggle_collapse(task_index, cx)
                        }))
                        .child(chevron),
                );
            if renaming == Some(task_index) {
                header = header.child(
                    div().w(px(280.)).h(px(28.)).flex().items_center().child(
                        Input::new(&self.rename_input)
                            .appearance(false)
                            .bordered(false)
                            .with_size(Size::Large),
                    ),
                );
            } else {
                header = header.child(
                    div()
                        .id(("task-name", task_index))
                        .cursor_pointer()
                        .text_size(px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            shell.start_rename(task_index, window, cx)
                        }))
                        .child(task.name.clone()),
                );
            }
            header = header.child(div().flex_1());
            if !last_title.is_empty() {
                header = header.child(
                    div()
                        .max_w(px(240.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(13.))
                        .text_color(rgb(text_dim()))
                        .child(last_title),
                );
            }
            if let Some(date) = date {
                header = header.child(
                    div()
                        .whitespace_nowrap()
                        .text_size(px(13.))
                        .text_color(rgb(text_dim()))
                        .child(date),
                );
            }
            header = header.child(
                div()
                    .id(("task-delete", task_index))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(28.))
                    .rounded(px(6.))
                    .hover(|style| style.bg(rgb(hover_bg())))
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.delete_task(task_index, window, cx)
                    }))
                    .child(
                        Icon::new(IconName::Trash)
                            .with_size(Size::Small)
                            .text_color(rgb(text_dim())),
                    ),
            );

            let task_id = task.id;
            // Row widths for this task, measured from the row column at prepaint.
            let row_widths = Rc::new(RefCell::new(Vec::new()));
            let mut rows: Vec<AnyElement> = Vec::new();
            if !task.collapsed {
                for (tab_index, tab) in visible_tabs {
                    let row_widths = row_widths.clone();
                    let title = if tab.title.is_empty() {
                        tab.url.clone()
                    } else {
                        tab.title.clone()
                    };
                    let title = if tab.private {
                        format!("⊘ {title}")
                    } else {
                        title
                    };
                    rows.push(
                        div()
                            // Tab ids are unique across tasks; index math
                            // collided once a task held 50+ tabs.
                            .id(("task-tab", tab.id as usize))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .h(px(40.))
                            .px(px(12.))
                            .rounded(px(5.))
                            .hover(|style| style.bg(rgb(hover_bg())))
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                shell.select_task(task_index, window, cx);
                                shell.activate(tab_index, window, cx);
                            }))
                            .on_drag(
                                DraggedTab {
                                    task: task.id,
                                    from: tab_index,
                                    title: title.clone(),
                                },
                                move |dragged: &DraggedTab, _offset, _window, cx| {
                                    let title = dragged.title.clone();
                                    let width = row_widths.borrow().get(tab_index).copied();
                                    cx.new(move |_| DragGhost { title, width })
                                },
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .overflow_hidden()
                                    .text_size(px(15.))
                                    .child(title),
                            )
                            .child(
                                div().flex_1().flex().justify_end().child(
                                    div()
                                        .overflow_hidden()
                                        .text_size(px(14.))
                                        .text_color(rgb(text_dim()))
                                        .child(tab.url.clone()),
                                ),
                            )
                            .on_drop(cx.listener(
                                move |shell, dragged: &DraggedTab, _window, cx| {
                                    shell.move_tab_across(
                                        dragged.task,
                                        dragged.from,
                                        task_id,
                                        Some(tab_index),
                                        cx,
                                    )
                                },
                            ))
                            .into_any_element(),
                    );
                }
            }

            sections.push(
                div()
                    .flex()
                    .flex_col()
                    .pt(px(6.))
                    .child(header)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .on_children_prepainted(move |bounds, _window, _cx| {
                                let mut widths = row_widths.borrow_mut();
                                widths.clear();
                                widths.extend(
                                    bounds.iter().map(|bounds| f32::from(bounds.size.width)),
                                );
                            })
                            .children(rows),
                    )
                    .on_drop(
                        cx.listener(move |shell, dragged: &DraggedTab, _window, cx| {
                            shell.move_tab_across(dragged.task, dragged.from, task_id, None, cx)
                        }),
                    )
                    .into_any_element(),
            );
        }

        let strip =
            div()
                .relative()
                .flex_none()
                .h(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .w(px(450.))
                        .h(px(26.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .rounded(px(4.))
                        .bg(rgb(hover_bg()))
                        .px(px(8.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(rgb(text_dim()))
                                .child("⌕"),
                        )
                        .child(
                            Input::new(&self.task_search)
                                .appearance(false)
                                .bordered(false)
                                .with_size(Size::Small),
                        ),
                )
                .child(div().absolute().right(px(8.)).child(
                    icon_button("tasks-close", "≡").text_size(px(18.)).on_click(
                        cx.listener(|shell, _, window, cx| shell.toggle_overlay(window, cx)),
                    ),
                ));

        Some(
            div()
                .id("task-overlay")
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0()
                .bg(rgb(page_bg()))
                .flex()
                .flex_col()
                .child(strip)
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .px(px(75.))
                        .flex()
                        .flex_col()
                        .children(sections)
                        .child(
                            div()
                                .id("new-task")
                                .cursor_pointer()
                                .mt(px(16.))
                                .h(px(44.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(6.))
                                .bg(rgb(subtle_bg()))
                                .hover(|style| style.bg(rgb(subtle_hover())))
                                .text_size(px(15.))
                                .on_click(
                                    cx.listener(|shell, _, window, cx| shell.new_task(window, cx)),
                                )
                                .child("New Task"),
                        ),
                )
                .into_any_element(),
        )
    }
}
