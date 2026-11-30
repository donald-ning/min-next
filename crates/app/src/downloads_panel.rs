//! Download dropdown panel.

use crate::Shell;
use crate::downloads::{DownloadDrag, DownloadState, download_status, file_drag_payload};
use crate::types::*;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, FontWeight, div, px, rgb};

impl Shell {
    pub(crate) fn downloads_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.downloads_open || self.downloads.is_empty() {
            return None;
        }
        let entries = self.downloads.clone();
        let mut rows: Vec<AnyElement> = Vec::with_capacity(entries.len() + 1);
        rows.push(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .h(px(30.))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Downloads"),
                )
                .child(
                    div()
                        .id("downloads-clear")
                        .cursor_pointer()
                        .px(px(6.))
                        .h(px(22.))
                        .flex()
                        .items_center()
                        .rounded(px(4.))
                        .text_size(px(12.))
                        .text_color(rgb(text_dim()))
                        .hover(|style| style.bg(rgb(hover_bg())))
                        .on_click(cx.listener(|shell, _, _window, cx| {
                            shell.downloads.retain(|entry| {
                                matches!(entry.state, DownloadState::Active | DownloadState::Paused)
                            });
                            cx.notify();
                        }))
                        .child("Clear"),
                )
                .child(
                    div()
                        .id("downloads-close")
                        .cursor_pointer()
                        .w(px(22.))
                        .h(px(22.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.))
                        .text_size(px(14.))
                        .text_color(rgb(text_dim()))
                        .hover(|style| style.bg(rgb(hover_bg())))
                        .on_click(cx.listener(|shell, _, _window, cx| shell.close_downloads(cx)))
                        .child("×"),
                )
                .into_any_element(),
        );

        for (index, entry) in entries.iter().enumerate() {
            let status = download_status(entry);
            let fraction = if entry.total > 0 {
                (entry.received as f32 / entry.total as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let done = entry.state == DownloadState::Done;
            let failed = entry.state == DownloadState::Failed;
            let paused = entry.state == DownloadState::Paused;
            let mut row = div()
                .id(("download", index))
                .flex()
                .flex_col()
                .gap(px(4.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(5.))
                .hover(|style| style.bg(rgb(hover_bg())));
            if done {
                let path = entry.file.clone();
                row = row
                    .cursor_pointer()
                    .on_click(cx.listener(move |_shell, _, _window, _cx| open_download(&path)))
                    .on_drag(
                        DownloadDrag {
                            path: entry.file.clone(),
                            name: entry.name.clone(),
                        },
                        |drag: &DownloadDrag, _offset, _window, cx| {
                            let title = drag.name.clone();
                            cx.new(|_| DragGhost { title, width: None })
                        },
                    )
                    .external_drag_payload::<DownloadDrag>(|drag, _window, _cx| {
                        Some(file_drag_payload(&drag.path))
                    });
            }
            let mut title = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .text_size(px(14.))
                        .child(entry.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(text_dim()))
                        .child(status),
                );
            if !done && !failed {
                let file = entry.file.clone();
                let action = if paused {
                    DownloadAction::Resume
                } else {
                    DownloadAction::Pause
                };
                let label = if paused { "Resume" } else { "Pause" };
                title = title
                    .child(
                        div()
                            .id(("download-toggle", index))
                            .cursor_pointer()
                            .px(px(4.))
                            .h(px(20.))
                            .flex()
                            .items_center()
                            .rounded(px(4.))
                            .text_size(px(12.))
                            .hover(|style| style.bg(rgb(row_hover())))
                            .on_click(cx.listener(move |shell, _, _window, cx| {
                                cx.stop_propagation();
                                shell.control_download(&file, action, cx);
                            }))
                            .child(label),
                    )
                    .child({
                        let file = entry.file.clone();
                        div()
                            .id(("download-cancel", index))
                            .cursor_pointer()
                            .px(px(4.))
                            .h(px(20.))
                            .flex()
                            .items_center()
                            .rounded(px(4.))
                            .text_size(px(12.))
                            .text_color(rgb(text_dim()))
                            .hover(|style| style.bg(rgb(row_hover())))
                            .on_click(cx.listener(move |shell, _, _window, cx| {
                                cx.stop_propagation();
                                shell.control_download(&file, DownloadAction::Cancel, cx);
                            }))
                            .child("Cancel")
                    });
            }
            if done {
                let source = entry.file.clone();
                let suggested = entry.name.clone();
                title = title.child(
                    div()
                        .id(("download-save", index))
                        .cursor_pointer()
                        .px(px(4.))
                        .h(px(20.))
                        .flex()
                        .items_center()
                        .rounded(px(4.))
                        .text_size(px(12.))
                        .hover(|style| style.bg(rgb(row_hover())))
                        .on_click(cx.listener(move |_shell, _, _window, cx| {
                            cx.stop_propagation();
                            if let Some(path) = crate::save_panel::save_copy(&source, &suggested) {
                                tracing::info!("download: saved a copy to {path}");
                            }
                            cx.notify();
                        }))
                        .child("Save…"),
                );
            }
            if done || failed {
                let path = entry.file.clone();
                let reveal = done;
                title = title.child(
                    div()
                        .id(("download-reveal", index))
                        .cursor_pointer()
                        .px(px(4.))
                        .h(px(20.))
                        .flex()
                        .items_center()
                        .rounded(px(4.))
                        .text_size(px(12.))
                        .text_color(rgb(text_dim()))
                        .hover(|style| style.bg(rgb(row_hover())))
                        .on_click(cx.listener(move |shell, _, _window, cx| {
                            cx.stop_propagation();
                            if !path.is_empty() {
                                if reveal {
                                    reveal_download(&path);
                                } else {
                                    shell.downloads.retain(|entry| entry.file != path);
                                    cx.notify();
                                }
                            }
                        }))
                        .child(if reveal { "⌕" } else { "×" }),
                );
            }
            row = row.child(title);
            if matches!(entry.state, DownloadState::Active | DownloadState::Paused) {
                row = row.child(
                    div()
                        .h(px(3.))
                        .w_full()
                        .rounded(px(2.))
                        .bg(rgb(track_bg()))
                        .child(
                            div()
                                .h_full()
                                .w(px(208. * fraction))
                                .rounded(px(2.))
                                .bg(rgb(0x0b62c4)),
                        ),
                );
            }
            rows.push(row.into_any_element());
        }

        Some(
            div()
                .id("downloads-panel")
                .absolute()
                .top(px(TITLEBAR_HEIGHT))
                .right(px(4.))
                .w(px(300.))
                .px(px(4.))
                .py(px(4.))
                .rounded(px(8.))
                .bg(rgb(page_bg()))
                .border_1()
                .border_color(rgb(border()))
                .occlude()
                .children(rows)
                .into_any_element(),
        )
    }
}

fn open_download(path: &str) {
    let _ = std::process::Command::new("open").arg(path).spawn();
}

fn reveal_download(path: &str) {
    let _ = std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn();
}
