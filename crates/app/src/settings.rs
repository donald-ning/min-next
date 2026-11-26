//! Settings sheet: history recording, clearing and custom bangs.

use crate::Shell;
use crate::types::*;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Sizable, Size};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, FontWeight, div, px, rgb, rgba};

impl Shell {
    pub(crate) fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.close_find(cx);
        self.set_page_focus(false);
        self.settings_open = true;
        self.menu_open = false;
        self.palette_open = false;
        self.overlay = false;
        self.mode = Mode::Tabs;
        self.query.clear();
        self.history_entries = self
            .storage
            .as_ref()
            .and_then(|storage| storage.visit_count().ok())
            .unwrap_or(0);
        self.refresh_passwords();
        cx.notify();
    }

    pub(crate) fn close_settings(&mut self, cx: &mut Context<Self>) {
        if self.settings_open {
            self.settings_open = false;
            self.set_page_focus(true);
            cx.notify();
        }
    }

    pub(crate) fn toggle_record_history(&mut self, cx: &mut Context<Self>) {
        self.record_history = !self.record_history;
        if let Some(storage) = &self.storage {
            let value = if self.record_history { "true" } else { "false" };
            if let Err(error) = storage.set_setting("record_history", value) {
                tracing::debug!("settings save: {error}");
            }
        }
        cx.notify();
    }

    pub(crate) fn clear_history(&mut self, cx: &mut Context<Self>) {
        if let Some(storage) = &self.storage
            && let Err(error) = storage.clear_history()
        {
            tracing::debug!("history clear: {error}");
        }
        self.history_entries = 0;
        cx.notify();
    }

    pub(crate) fn settings_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.settings_open {
            return None;
        }
        let record = self.record_history;
        let entries = self.history_entries;
        let saved_passwords = self.passwords.len();
        Some(
            div()
                .id("settings")
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0()
                .bg(rgba(0x00000026))
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .child(
                    div()
                        .w(px(460.))
                        .rounded(px(12.))
                        .bg(rgb(page_bg()))
                        .border_1()
                        .border_color(rgb(border()))
                        .p(px(20.))
                        .flex()
                        .flex_col()
                        .gap(px(14.))
                        .child(
                            div()
                                .text_size(px(16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Settings"),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().text_size(px(14.)).child("Record browsing history"))
                                .child(
                                    div()
                                        .id("toggle-history")
                                        .cursor_pointer()
                                        .h(px(26.))
                                        .px(px(12.))
                                        .rounded(px(6.))
                                        .bg(rgb(subtle_bg()))
                                        .hover(|style| style.bg(rgb(subtle_hover())))
                                        .flex()
                                        .items_center()
                                        .text_size(px(13.))
                                        .on_click(cx.listener(|shell, _, _window, cx| {
                                            shell.toggle_record_history(cx)
                                        }))
                                        .child(if record { "On" } else { "Off" }),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(14.))
                                        .text_color(rgb(text_dim()))
                                        .child(format!("History entries: {entries}")),
                                )
                                .child(
                                    div()
                                        .id("clear-history")
                                        .cursor_pointer()
                                        .h(px(26.))
                                        .px(px(12.))
                                        .rounded(px(6.))
                                        .bg(rgb(subtle_bg()))
                                        .hover(|style| style.bg(rgb(subtle_hover())))
                                        .flex()
                                        .items_center()
                                        .text_size(px(13.))
                                        .on_click(cx.listener(|shell, _, _window, cx| {
                                            shell.clear_history(cx)
                                        }))
                                        .child("Clear History"),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().text_size(px(14.)).child("Saved Passwords"))
                                .child(
                                    div()
                                        .id("open-passwords")
                                        .cursor_pointer()
                                        .h(px(26.))
                                        .px(px(12.))
                                        .rounded(px(6.))
                                        .bg(rgb(subtle_bg()))
                                        .hover(|style| style.bg(rgb(subtle_hover())))
                                        .flex()
                                        .items_center()
                                        .text_size(px(13.))
                                        .on_click(cx.listener(|shell, _, _window, cx| {
                                            shell.close_settings(cx);
                                            shell.toggle_passwords(cx);
                                        }))
                                        .child(format!("Manage ({})", saved_passwords)),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(8.))
                                .pt(px(4.))
                                .child(
                                    div()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("Custom bangs"),
                                )
                                .child(
                                    div().text_size(px(12.)).text_color(rgb(text_dim())).child(
                                        "Type !phrase and a URL; %s becomes the search text.",
                                    ),
                                )
                                .children(self.custom_bangs.iter().take(8).enumerate().map(
                                    |(index, bang)| {
                                        let phrase = bang.phrase.clone();
                                        div()
                                            .id(("custom-bang", index))
                                            .flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .h(px(24.))
                                            .child(
                                                div()
                                                    .w(px(96.))
                                                    .overflow_hidden()
                                                    .text_size(px(13.))
                                                    .child(format!("!{}", bang.phrase)),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .overflow_hidden()
                                                    .text_size(px(12.))
                                                    .text_color(rgb(text_dim()))
                                                    .child(bang.redirect.clone()),
                                            )
                                            .child(
                                                div()
                                                    .id(("custom-bang-remove", index))
                                                    .cursor_pointer()
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .size(px(20.))
                                                    .rounded(px(4.))
                                                    .text_size(px(13.))
                                                    .text_color(rgb(text_dim()))
                                                    .hover(|style| style.bg(rgb(subtle_hover())))
                                                    .on_click(cx.listener(
                                                        move |shell, _, _window, cx| {
                                                            shell.remove_custom_bang(&phrase, cx)
                                                        },
                                                    ))
                                                    .child("×"),
                                            )
                                            .into_any_element()
                                    },
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .child(
                                            div()
                                                .flex_1()
                                                .h(px(30.))
                                                .flex()
                                                .items_center()
                                                .rounded(px(6.))
                                                .bg(rgb(subtle_bg()))
                                                .px(px(8.))
                                                .child(
                                                    Input::new(&self.bang_input)
                                                        .appearance(false)
                                                        .bordered(false)
                                                        .with_size(Size::Small),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id("add-bang")
                                                .cursor_pointer()
                                                .h(px(28.))
                                                .px(px(12.))
                                                .rounded(px(6.))
                                                .bg(rgb(subtle_bg()))
                                                .hover(|style| style.bg(rgb(subtle_hover())))
                                                .flex()
                                                .items_center()
                                                .text_size(px(13.))
                                                .on_click(cx.listener(|shell, _, window, cx| {
                                                    shell.add_custom_bang(window, cx)
                                                }))
                                                .child("Add"),
                                        ),
                                ),
                        )
                        .child(
                            div().flex().justify_end().child(
                                div()
                                    .id("settings-done")
                                    .cursor_pointer()
                                    .h(px(28.))
                                    .px(px(16.))
                                    .rounded(px(6.))
                                    .bg(rgb(subtle_bg()))
                                    .hover(|style| style.bg(rgb(subtle_hover())))
                                    .flex()
                                    .items_center()
                                    .text_size(px(13.))
                                    .on_click(
                                        cx.listener(|shell, _, _window, cx| {
                                            shell.close_settings(cx)
                                        }),
                                    )
                                    .child("Done"),
                            ),
                        ),
                )
                .into_any_element(),
        )
    }
}
