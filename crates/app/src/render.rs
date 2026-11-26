//! Root view layout: chrome, overlays and modals in z-order.

use crate::types::*;
use crate::*;
use gpui_kit::{AnyElement, Context, Window, div, px, rgb};

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(all(feature = "cef", target_os = "macos"))]
        crate::appkit::set_page_capture(self.page_captures_input());

        let overlay = self.search_overlay(cx);
        let titlebar = self.titlebar(cx);

        let root = div()
            .id("root")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .text_color(rgb(text()))
            .track_focus(&self.content_focus);
        // CEF fills the page area below GPUI's transparent view; mock builds
        // keep an opaque page background.
        #[cfg(not(all(feature = "cef", target_os = "macos")))]
        let root = root.bg(rgb(page_bg()));
        root.child(titlebar)
            .child(
                div()
                    .id("page-area")
                    .flex_1()
                    .relative()
                    .children(self.page_content(cx)),
            )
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

impl Shell {
    /// Blank tabs show the GPUI new-tab page; loaded pages leave the area to CEF.
    fn page_content(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.active_tab_is_blank() {
            return Some(self.new_tab_page(cx));
        }
        if ENGINE_NAME == "mock" {
            return Some(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(rgb(disabled_text()))
                    .child("mock engine · build with --features cef for web content")
                    .into_any_element(),
            );
        }
        None
    }

    /// Page-area clicks belong to CEF unless the editor, an overlay or the
    /// GPUI new-tab page is up.
    #[cfg(all(feature = "cef", target_os = "macos"))]
    fn page_captures_input(&self) -> bool {
        self.mode == Mode::Search
            || self.overlay
            || self.menu_open
            || self.find_open
            || self.palette_open
            || self.settings_open
            || self.downloads_open
            || self.passwords_open
            || self.focus_warning
            || self.active_tab_is_blank()
    }
}
