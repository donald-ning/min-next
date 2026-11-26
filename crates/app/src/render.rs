//! Root view layout: chrome, overlays and modals in z-order.

use crate::types::*;
use crate::*;
use gpui_kit::{Context, Window, div, px, rgb};

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let overlay = self.search_overlay(cx);
        let titlebar = self.titlebar(cx);

        div()
            .id("root")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(PAGE_BG))
            .text_color(rgb(TEXT))
            .track_focus(&self.content_focus)
            .on_action(cx.listener(|shell, _: &NewTab, window, cx| shell.new_tab(window, cx)))
            .on_action(cx.listener(|shell, _: &CloseTab, window, cx| {
                let index = shell.active_index();
                shell.close_tab(index, window, cx)
            }))
            .on_action(
                cx.listener(|shell, _: &FocusLocation, window, cx| {
                    shell.focus_location(window, cx)
                }),
            )
            .on_action(
                cx.listener(|shell, _: &StopOrDismiss, _window, cx| shell.stop_or_dismiss(cx)),
            )
            .on_action(cx.listener(|shell, _: &GoBack, _window, cx| shell.go_back(cx)))
            .on_action(cx.listener(|shell, _: &GoForward, _window, cx| shell.go_forward(cx)))
            .on_action(cx.listener(|shell, _: &ReloadPage, _window, cx| shell.reload(cx)))
            .on_action(cx.listener(|shell, _: &NextTab, window, cx| shell.next_tab(window, cx)))
            .on_action(cx.listener(|shell, _: &PrevTab, window, cx| shell.prev_tab(window, cx)))
            .on_action(
                cx.listener(|shell, _: &RestoreTab, window, cx| shell.restore_tab(window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectFirstTab, window, cx| shell.select_first(window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectLastTab, window, cx| shell.select_last(window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectTab1, window, cx| shell.activate(0, window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectTab2, window, cx| shell.activate(1, window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectTab3, window, cx| shell.activate(2, window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectTab4, window, cx| shell.activate(3, window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectTab5, window, cx| shell.activate(4, window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectTab6, window, cx| shell.activate(5, window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectTab7, window, cx| shell.activate(6, window, cx)),
            )
            .on_action(
                cx.listener(|shell, _: &SelectTab8, window, cx| shell.activate(7, window, cx)),
            )
            .on_action(cx.listener(|shell, _: &MoveTabLeft, _window, cx| shell.move_tab_left(cx)))
            .on_action(cx.listener(|shell, _: &MoveTabRight, _window, cx| shell.move_tab_right(cx)))
            .on_action(cx.listener(|shell, _: &NewTask, window, cx| shell.new_task(window, cx)))
            .on_action(
                cx.listener(|shell, _: &NewPrivateTab, window, cx| {
                    shell.new_private_tab(window, cx)
                }),
            )
            .on_action(
                cx.listener(|shell, _: &ToggleTasks, window, cx| shell.toggle_overlay(window, cx)),
            )
            .on_action(cx.listener(|shell, _: &NextTask, window, cx| shell.next_task(window, cx)))
            .on_action(cx.listener(|shell, _: &PrevTask, window, cx| shell.prev_task(window, cx)))
            .on_action(
                cx.listener(|shell, _: &ToggleBookmark, _window, cx| shell.toggle_bookmark(cx)),
            )
            .on_action(cx.listener(|shell, _: &ShowBookmarks, window, cx| {
                shell.open_place_view(PlaceView::Bookmarks, window, cx)
            }))
            .on_action(cx.listener(|shell, _: &ShowHistory, window, cx| {
                shell.open_place_view(PlaceView::History, window, cx)
            }))
            .on_action(cx.listener(|shell, _: &FindInPage, window, cx| shell.open_find(window, cx)))
            .on_action(cx.listener(|shell, _: &ZoomIn, _window, cx| shell.zoom_tab(ZOOM_STEP, cx)))
            .on_action(
                cx.listener(|shell, _: &ZoomOut, _window, cx| shell.zoom_tab(-ZOOM_STEP, cx)),
            )
            .on_action(cx.listener(|shell, _: &ZoomReset, _window, cx| shell.reset_zoom(cx)))
            .child(titlebar)
            .child(div().flex_1().flex().items_center().justify_center().child(
                div().text_size(px(12.)).text_color(rgb(0xc7c9cc)).child(
                    if ENGINE_NAME == "mock" {
                        "mock engine · build with --features cef for web content"
                    } else {
                        ""
                    },
                ),
            ))
            .children(self.task_overlay(cx))
            .children(self.find_bar(cx))
            .children(
                if self.mode == Mode::Search && !self.overlay && !self.menu_open {
                    Some(
                        div()
                            .id("edit-mode-catcher")
                            .absolute()
                            .top(px(CHROME_HEIGHT))
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .on_click(
                                cx.listener(|shell, _, _window, cx| shell.dismiss_search(cx)),
                            ),
                    )
                } else {
                    None
                },
            )
            .children(overlay)
            .children(self.menu_panel(cx))
            .children(self.palette_panel(cx))
            .children(self.settings_panel(cx))
            .children(self.focus_warning_modal(cx))
    }
}
