//! Title bar chrome and shared compact-button helpers.

use crate::Shell;
use crate::types::*;
use gpui_kit::SharedString;
use gpui_kit::component::input::Input;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Sizable, Size};
use gpui_kit::prelude::*;
use gpui_kit::{
    Animation, AnimationExt, AnyElement, Context, Div, MouseButton, ObjectFit, ScrollEvent,
    Stateful, WindowControlArea, div, img, px, rgb,
};
use std::cell::RefCell;
use std::rc::Rc;

impl Shell {
    pub(crate) fn titlebar(&mut self, compact: bool, cx: &mut Context<Self>) -> AnyElement {
        let active = self.active_index();
        let mode = self.mode;
        let hovered = self.hovered_tab;
        let current_task_id = self.task().id;
        let now = crate::types::now_epoch();
        let tab_count = self.tabs().len();
        let show_dividers = self.show_tab_dividers;
        // Measured from the strip's children at prepaint; the drag ghost copies
        // the source tab's box (Min's `gu-mirror` keeps the tab's width).
        let tab_widths = Rc::new(RefCell::new(Vec::new()));

        let middle = match mode {
            Mode::Tabs => {
                let tabs: Vec<AnyElement> = self
                    .tabs()
                    .iter()
                    .enumerate()
                    .map(|(index, tab)| {
                        let tab_widths = tab_widths.clone();
                        let is_active = index == active;
                        let faded = crate::min_rules::tab_faded(is_active, tab.last_activity, now);
                        let tooltip = crate::min_rules::tab_tooltip(&tab.title, tab.private);
                        let label = tab_display_label(
                            &tab.title,
                            &tab.url,
                            tab.is_loading,
                            is_active && hovered == Some(index),
                        );
                        let bookmarked = self.bookmark_urls.contains(&tab.url);
                        let marker = if tab.private {
                            "⊘"
                        } else if bookmarked {
                            "★"
                        } else {
                            ""
                        };
                        let label = if !marker.is_empty() && !label.is_empty() {
                            format!("{marker} {label}")
                        } else {
                            label
                        };
                        // Min: clicking the active tab opens the tab editor; the close
                        // button appears on hover and middle-click closes any tab.
                        let mut cell = div()
                            .id(("tab", index))
                            .flex()
                            .flex_1()
                            .min_w(px(if is_active { 168. } else { 125. }))
                            .h_full()
                            .items_center()
                            .gap(px(6.))
                            .px(px(8.))
                            .bg(rgb(if is_active {
                                tab_active_bg()
                            } else if hovered == Some(index) {
                                tab_hover_bg()
                            } else {
                                chrome_bg()
                            }))
                            .text_size(px(if compact { 14. } else { 15. }))
                            .opacity(if faded { 0.55 } else { 1.0 })
                            .text_color(rgb(text()))
                            .tooltip(move |_, cx| {
                                let text = tooltip.clone();
                                cx.new(move |_| Tooltip::new(text)).into()
                            })
                            .cursor_pointer()
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                if index == shell.active_index() {
                                    shell.focus_location(window, cx);
                                } else {
                                    shell.activate(index, window, cx);
                                }
                            }))
                            .on_mouse_down(
                                MouseButton::Middle,
                                cx.listener(move |shell, _, window, cx| {
                                    shell.close_tab(index, window, cx)
                                }),
                            )
                            .on_hover(cx.listener(move |shell, hovered: &bool, _window, cx| {
                                let target = if *hovered { Some(index) } else { None };
                                if shell.hovered_tab != target {
                                    shell.hovered_tab = target;
                                    cx.notify();
                                }
                            }))
                            .on_drag(
                                DraggedTab {
                                    task: current_task_id,
                                    from: index,
                                    title: label.clone(),
                                },
                                move |dragged: &DraggedTab, _offset, _window, cx| {
                                    let title = dragged.title.clone();
                                    let width = tab_widths.borrow().get(index).copied();
                                    cx.new(move |_| DragGhost { title, width })
                                },
                            )
                            .on_drop(cx.listener(
                                move |shell, dragged: &DraggedTab, _window, cx| {
                                    shell.move_tab(dragged.from, index, cx)
                                },
                            ))
                            .on_scroll(cx.listener(
                                move |shell, event: &ScrollEvent, window, cx| {
                                    shell.maybe_wheel_close(index, event, window, cx)
                                },
                            ));
                        if crate::min_rules::tab_shows_divider(show_dividers, index, tab_count) {
                            cell = cell.border_r_1().border_color(rgb(border()));
                        }
                        let favicon = if tab.private {
                            None
                        } else {
                            self.favicon_for(&tab.url)
                        };
                        if let Some(image) = favicon {
                            cell = cell.child(
                                img(image)
                                    .w(px(14.))
                                    .h(px(14.))
                                    .flex_none()
                                    .object_fit(ObjectFit::Contain),
                            );
                        } else if !tab.private && tab.url.starts_with("http") {
                            // Min's fallback when the site has no icon: its
                            // initial on a per-site colored square.
                            let host = crate::sites::host(&tab.url);
                            cell = cell.child(
                                div()
                                    .flex_none()
                                    .size(px(14.))
                                    .rounded(px(3.))
                                    .bg(rgb(crate::sites::color(&host)))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(px(9.))
                                    .text_color(rgb(0xffffff))
                                    .child(crate::sites::initial(&host).to_string()),
                            );
                        }
                        // Min's `.tab-item .title`: 15 px, `white-space: nowrap`,
                        // clipped by `.title-container { overflow: hidden }` with
                        // no `text-overflow`, so long titles are cut, not ellipsized.
                        cell = cell.child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .child(label),
                        );
                        if hovered == Some(index) {
                            cell = cell.child(
                                div()
                                    .id(("tab-close", index))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .size(px(18.))
                                    .rounded(px(4.))
                                    .text_size(px(13.))
                                    .text_color(rgb(text_dim()))
                                    .hover(|style| style.bg(rgb(hover_bg())))
                                    .on_click(cx.listener(move |shell, _, window, cx| {
                                        shell.close_tab(index, window, cx)
                                    }))
                                    .child("×"),
                            );
                        }
                        if self.closing_tabs.iter().any(|closing| closing.id == tab.id) {
                            // GPUI has no element-level translate, so Min's
                            // slide-out becomes a fade over the same 150 ms.
                            return cell
                                .with_animation(
                                    ("tab-closing", tab.id as usize),
                                    Animation::new(std::time::Duration::from_millis(TAB_CLOSE_MS)),
                                    |cell, progress| cell.opacity(1.0 - progress),
                                )
                                .into_any_element();
                        }
                        cell.into_any_element()
                    })
                    .collect();

                div()
                    .flex()
                    .flex_1()
                    .h_full()
                    .items_center()
                    .child({
                        let mut nav = div().flex().items_center().h_full();
                        if !self.focus_mode {
                            nav = nav.child(
                                div()
                                    .id("back")
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .w(px(32.))
                                    .h_full()
                                    .text_color(rgb(if self.active_tab().can_go_back {
                                        text()
                                    } else {
                                        disabled_text()
                                    }))
                                    .text_size(px(20.))
                                    .on_click(
                                        cx.listener(|shell, _, _window, cx| shell.go_back(cx)),
                                    )
                                    .child("‹"),
                            );
                            if self.active_tab().can_go_forward {
                                nav =
                                    nav.child(
                                        div()
                                            .id("forward")
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .w(px(32.))
                                            .h_full()
                                            .text_size(px(20.))
                                            .on_click(cx.listener(|shell, _, _window, cx| {
                                                shell.go_forward(cx)
                                            }))
                                            .child("›"),
                                    );
                            }
                        }
                        nav
                    })
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .h_full()
                            .items_center()
                            .on_children_prepainted(move |bounds, _window, _cx| {
                                let mut widths = tab_widths.borrow_mut();
                                widths.clear();
                                widths.extend(
                                    bounds.iter().map(|bounds| f32::from(bounds.size.width)),
                                );
                            })
                            .id("tab-strip")
                            .overflow_x_scroll()
                            .restrict_scroll_to_axis()
                            .children(tabs),
                    )
            }
            Mode::Search => div().flex().flex_1().h_full().items_center().child(
                div()
                    .flex()
                    .flex_1()
                    .h_full()
                    .items_center()
                    .px(px(8.))
                    .child(
                        Input::new(&self.input)
                            .appearance(false)
                            .bordered(false)
                            .with_size(Size::Large),
                    )
                    .child({
                        // Min's tab editor keeps a bookmark star next to the
                        // address field.
                        let url = self.active_tab().url.clone();
                        let star: AnyElement = if url.starts_with("http") {
                            let marked = self.bookmark_urls.contains(&url);
                            icon_button("edit-bookmark", if marked { "★" } else { "☆" })
                                .text_size(px(16.))
                                .on_click(
                                    cx.listener(|shell, _, _window, cx| shell.toggle_bookmark(cx)),
                                )
                                .into_any_element()
                        } else {
                            div().w(px(0.)).into_any_element()
                        };
                        star
                    }),
            ),
        };

        div()
            .flex_none()
            .h(px(TITLEBAR_HEIGHT))
            .flex()
            .items_center()
            .pl(px(TITLEBAR_LEFT_INSET))
            .bg(rgb(chrome_bg()))
            .border_b_1()
            .border_color(rgb(border()))
            .window_control_area(WindowControlArea::Drag)
            .child(middle)
            .child(div().flex().items_center().gap(px(2.)).child({
                let mut actions = div().flex().items_center().gap(px(2.));
                if !self.focus_mode {
                    actions =
                        actions.child(icon_button("new-tab", "+").text_size(px(22.)).on_click(
                            cx.listener(|shell, _, window, cx| shell.new_tab(window, cx)),
                        ));
                    actions = actions.child(icon_button("tasks", "≡").text_size(px(18.)).on_click(
                        cx.listener(|shell, _, window, cx| shell.toggle_overlay(window, cx)),
                    ));
                }
                if !self.downloads.is_empty() {
                    let active = self.active_downloads();
                    let label = if active > 0 {
                        format!("⤓ {active}")
                    } else {
                        "⤓".to_string()
                    };
                    actions = actions.child(
                        div()
                            .id("downloads")
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .h(px(28.))
                            .px(px(7.))
                            .rounded(px(6.))
                            .text_size(px(13.))
                            .text_color(rgb(text()))
                            .hover(|style| style.bg(rgb(hover_bg())))
                            .on_click(
                                cx.listener(|shell, _, _window, cx| shell.toggle_downloads(cx)),
                            )
                            .child(label),
                    );
                }
                actions = actions.child(
                    icon_button("menu", "⋯")
                        .text_size(px(18.))
                        .on_click(cx.listener(|shell, _, _window, cx| shell.toggle_menu(cx))),
                );
                actions
            }))
            .into_any_element()
    }
}

pub(crate) fn menu_row(
    id: &'static str,
    label: impl Into<SharedString>,
    shortcut: &'static str,
) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_between()
        .h(px(32.))
        .px(px(10.))
        .rounded(px(4.))
        .text_size(px(14.))
        .hover(|style| style.bg(rgb(hover_bg())))
        .child(label)
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(text_dim()))
                .child(shortcut),
        )
}

pub(crate) fn icon_button(id: &'static str, glyph: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .size(px(36.))
        .rounded(px(6.))
        .text_color(rgb(text()))
        .text_size(px(16.))
        .hover(|style| style.bg(rgb(hover_bg())))
        .child(glyph)
}
