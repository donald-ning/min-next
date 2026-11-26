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
            .children(self.downloads_panel(cx))
            .children(self.palette_panel(cx))
            .children(self.settings_panel(cx))
            .children(self.passwords_panel(cx))
            .children(self.focus_warning_modal(cx))
    }
}
