//! Saved-passwords overlay.

use crate::Shell;
use crate::password::{keychain_delete, open_system_passwords};
use crate::types::*;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, FontWeight, div, px, rgb, rgba};

impl Shell {
    pub(crate) fn toggle_passwords(&mut self, cx: &mut Context<Self>) {
        self.passwords_open = !self.passwords_open;
        self.settings_open = false;
        self.menu_open = false;
        self.palette_open = false;
        self.mode = Mode::Tabs;
        self.query.clear();
        if self.passwords_open {
            self.refresh_passwords();
        }
        cx.notify();
    }

    pub(crate) fn close_passwords(&mut self, cx: &mut Context<Self>) {
        if self.passwords_open {
            self.passwords_open = false;
            cx.notify();
        }
    }

    pub(crate) fn delete_password(&mut self, origin: &str, username: &str, cx: &mut Context<Self>) {
        if let Some(storage) = self.storage.as_ref()
            && let Err(error) = storage.remove_password(origin, username)
        {
            tracing::debug!("password remove: {error}");
        }
        let origin = origin.to_string();
        let username = username.to_string();
        self.refresh_passwords();
        self.set_status(format!("Removed login for {origin}"), cx);
        cx.notify();
        // `security` may block; delete the Keychain item off the UI thread.
        cx.spawn(async move |_this, cx| {
            cx.background_executor()
                .spawn(async move { keychain_delete(&origin, &username) })
                .await;
        })
        .detach();
    }

    pub(crate) fn passwords_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.passwords_open {
            return None;
        }
        let entries = self.passwords.clone();
        let mut rows: Vec<AnyElement> = Vec::with_capacity(entries.len());
        if entries.is_empty() {
            rows.push(
                div()
                    .px(px(4.))
                    .py(px(10.))
                    .text_size(px(13.))
                    .text_color(rgb(text_dim()))
                    .child("No saved passwords yet. Saving prompts appear on login forms.")
                    .into_any_element(),
            );
        }
        for (index, entry) in entries.iter().enumerate() {
            let origin = entry.origin.clone();
            let username = entry.username.clone();
            rows.push(
                div()
                    .id(("password-row", index))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(5.))
                    .hover(|style| style.bg(rgb(hover_bg())))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_size(px(14.)).child(origin.clone()))
                            .child(div().text_size(px(12.)).text_color(rgb(text_dim())).child(
                                if username.is_empty() {
                                    "(no username)".to_string()
                                } else {
                                    username.clone()
                                },
                            )),
                    )
                    .child(
                        div()
                            .id(("password-delete", index))
                            .cursor_pointer()
                            .size(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .text_size(px(14.))
                            .text_color(rgb(text_dim()))
                            .hover(|style| style.bg(rgb(row_hover())))
                            .on_click(cx.listener(move |shell, _, _window, cx| {
                                shell.delete_password(&origin, &username, cx)
                            }))
                            .child("×"),
                    )
                    .into_any_element(),
            );
        }

        Some(
            div()
                .id("passwords")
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
                        .max_h(px(480.))
                        .rounded(px(12.))
                        .bg(rgb(page_bg()))
                        .border_1()
                        .border_color(rgb(border()))
                        .p(px(16.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .child(
                                    div()
                                        .flex_1()
                                        .text_size(px(16.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("Saved Passwords"),
                                )
                                .child(
                                    div()
                                        .id("open-system-passwords")
                                        .cursor_pointer()
                                        .px(px(8.))
                                        .h(px(26.))
                                        .mr(px(6.))
                                        .flex()
                                        .items_center()
                                        .rounded(px(5.))
                                        .text_size(px(13.))
                                        .bg(rgb(subtle_bg()))
                                        .hover(|style| style.bg(rgb(subtle_hover())))
                                        .on_click(cx.listener(|_shell, _, _window, _cx| {
                                            open_system_passwords()
                                        }))
                                        .child("System Passwords…"),
                                )
                                .child(
                                    div()
                                        .id("passwords-close")
                                        .cursor_pointer()
                                        .px(px(8.))
                                        .h(px(26.))
                                        .flex()
                                        .items_center()
                                        .rounded(px(5.))
                                        .text_size(px(13.))
                                        .bg(rgb(subtle_bg()))
                                        .hover(|style| style.bg(rgb(subtle_hover())))
                                        .on_click(cx.listener(|shell, _, _window, cx| {
                                            shell.close_passwords(cx)
                                        }))
                                        .child("Done"),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(text_dim()))
                                .child("Passwords are stored in the macOS Keychain."),
                        )
                        .children(self.status_message.as_ref().map(|(text, _)| {
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(text_dim()))
                                .child(text.clone())
                        }))
                        .child(div().flex().flex_col().gap(px(2.)).children(rows)),
                )
                .into_any_element(),
        )
    }
}
