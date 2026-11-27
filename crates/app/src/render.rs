//! Root view layout: chrome, overlays and modals in z-order.

use crate::types::*;
use crate::*;
use gpui_kit::{AnyElement, Context, FontWeight, Window, div, px, rgb};

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(all(feature = "cef", target_os = "macos"))]
        crate::appkit::set_page_capture(self.page_capture(_window));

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
            .children(self.zoom_hint_pill())
            .children(self.crash_page(cx))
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
            .children(if self.menu_open {
                Some(
                    div()
                        .id("menu-catcher")
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .on_click(cx.listener(|shell, _, _window, cx| {
                            shell.menu_open = false;
                            cx.notify();
                        })),
                )
            } else {
                None
            })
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

    /// Min-style zoom feedback: a small pill for 900 ms after Cmd+/-.
    fn zoom_hint_pill(&self) -> Option<AnyElement> {
        let (factor, _) = self.zoom_hint?;
        Some(
            div()
                .id("zoom-hint")
                .absolute()
                .top(px(CHROME_HEIGHT + 10.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .px(px(10.))
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .bg(rgb(subtle_bg()))
                        .border_1()
                        .border_color(rgb(border()))
                        .text_size(px(13.))
                        .child(format!("{}%", zoom_percent(factor))),
                )
                .into_any_element(),
        )
    }

    /// A renderer crash leaves Chromium's dead surface behind; this page lets
    /// the user reload without knowing a shortcut.
    fn crash_page(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.active_tab().crashed {
            return None;
        }
        Some(
            div()
                .id("crash-page")
                .absolute()
                .top(px(CHROME_HEIGHT))
                .left_0()
                .right_0()
                .bottom_0()
                .bg(rgb(page_bg()))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(10.))
                .occlude()
                .child(
                    div()
                        .text_size(px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Page crashed"),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(rgb(text_dim()))
                        .child("The page's renderer stopped. Reload it to continue."),
                )
                .child(
                    div()
                        .id("crash-reload")
                        .mt(px(4.))
                        .h(px(30.))
                        .px(px(14.))
                        .flex()
                        .items_center()
                        .rounded(px(6.))
                        .bg(rgb(subtle_bg()))
                        .cursor_pointer()
                        .hover(|style| style.bg(rgb(subtle_hover())))
                        .text_size(px(13.))
                        .child("Reload")
                        .on_click(cx.listener(|shell, _, _window, cx| shell.reload(cx))),
                )
                .into_any_element(),
        )
    }

    /// Page-area clicks belong to CEF unless a GPUI surface covers them. The
    /// find bar and downloads panel capture only their own rectangles so the
    /// rest of the page stays clickable (Min never blocks the page for them).
    fn page_capture(&self, window: &Window) -> PageCapture {
        let modal = self.mode == Mode::Search
            || self.overlay
            || self.menu_open
            || self.palette_open
            || self.settings_open
            || self.passwords_open
            || self.focus_warning
            || self.active_tab().crashed
            || self.active_tab_is_blank();
        if modal {
            return PageCapture::All;
        }
        let size = window.viewport_size();
        let regions = page_capture_regions(
            self.find_open,
            self.downloads_open,
            size.width.into(),
            size.height.into(),
        );
        if regions.is_empty() {
            PageCapture::None
        } else {
            PageCapture::Regions(regions)
        }
    }
}
