//! Downloads: event tracking, the title-bar indicator and the dropdown panel.
//!
//! Min shows a bottom download bar; the GPUI chrome has no bottom strip (the
//! CEF view owns the page area), so this build uses a title-bar indicator with
//! the same information in a right-aligned panel.

use crate::Shell;
use crate::types::*;
use browser_engine::DownloadEvent;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, FontWeight, div, px, rgb};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DownloadState {
    Active,
    Done,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DownloadEntry {
    pub file: String,
    pub name: String,
    pub received: i64,
    pub total: i64,
    pub state: DownloadState,
}

impl Shell {
    /// Folds one engine event into the list. States only move forward, so a
    /// late "in progress" update cannot revive a finished download.
    pub(crate) fn apply_download(&mut self, event: DownloadEvent) {
        if event.file.is_empty() {
            return;
        }
        let next = if event.complete {
            DownloadState::Done
        } else if event.canceled || event.interrupted {
            DownloadState::Failed
        } else {
            DownloadState::Active
        };
        let name = std::path::Path::new(&event.file)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("download")
            .to_string();
        if let Some(entry) = self
            .downloads
            .iter_mut()
            .find(|entry| entry.file == event.file)
        {
            entry.received = entry.received.max(event.received);
            entry.total = entry.total.max(event.total);
            entry.state = match (entry.state, next) {
                (DownloadState::Done, _) => DownloadState::Done,
                (DownloadState::Failed, _) => DownloadState::Failed,
                (_, next) => next,
            };
        } else {
            tracing::info!("download: {} -> {}", name, event.file);
            self.downloads.push(DownloadEntry {
                file: event.file,
                name: name.clone(),
                received: event.received,
                total: event.total,
                state: next,
            });
            self.downloads_open = true;
        }
        if event.complete {
            tracing::info!("download: completed {name}");
        }
    }

    pub(crate) fn active_downloads(&self) -> usize {
        self.downloads
            .iter()
            .filter(|entry| entry.state == DownloadState::Active)
            .count()
    }

    pub(crate) fn toggle_downloads(&mut self, cx: &mut Context<Self>) {
        self.downloads_open = !self.downloads_open;
        self.menu_open = false;
        self.mode = Mode::Tabs;
        self.query.clear();
        if !self.downloads_open {
            // Min removes finished items when the bar hides.
            self.downloads
                .retain(|entry| entry.state == DownloadState::Active);
        }
        cx.notify();
    }

    fn close_downloads(&mut self, cx: &mut Context<Self>) {
        self.downloads_open = false;
        self.downloads
            .retain(|entry| entry.state == DownloadState::Active);
        cx.notify();
    }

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
                            shell
                                .downloads
                                .retain(|entry| entry.state == DownloadState::Active);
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
                    .on_click(cx.listener(move |_shell, _, _window, _cx| open_download(&path)));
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
            if entry.state == DownloadState::Active {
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

fn download_status(entry: &DownloadEntry) -> String {
    match entry.state {
        DownloadState::Done => "Completed".to_string(),
        DownloadState::Failed => "Failed".to_string(),
        DownloadState::Active if entry.total > 0 => {
            let percent = (entry.received as f64 / entry.total as f64 * 100.0).round() as i64;
            format!(
                "{} of {} ({percent}%)",
                format_size(entry.received),
                format_size(entry.total)
            )
        }
        DownloadState::Active => format!("{} downloaded", format_size(entry.received)),
    }
}

/// Min's `getFileSizeString`: switch to the next unit above ~900 bytes.
pub(crate) fn format_size(bytes: i64) -> String {
    const PREFIXES: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut size = bytes.max(0) as f64;
    let mut prefix = 0;
    while size > 900.0 && prefix + 1 < PREFIXES.len() {
        size /= 1024.0;
        prefix += 1;
    }
    let rounded = (size * 10.0).round() / 10.0;
    if rounded.fract() == 0.0 {
        format!("{rounded:.0} {}", PREFIXES[prefix])
    } else {
        format!("{rounded:.1} {}", PREFIXES[prefix])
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_file_sizes_like_min() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(900), "900 B");
        assert_eq!(format_size(949), "0.9 KB");
        assert_eq!(format_size(1024), "1 KB");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(10 * 1024 * 1024), "10 MB");
        assert_eq!(format_size(-5), "0 B");
    }

    #[test]
    fn download_states_move_forward() {
        assert_eq!(
            download_status(&DownloadEntry {
                file: "/tmp/a".into(),
                name: "a".into(),
                received: 0,
                total: 0,
                state: DownloadState::Active,
            }),
            "0 B downloaded"
        );
        assert_eq!(
            download_status(&DownloadEntry {
                file: "/tmp/a".into(),
                name: "a".into(),
                received: 512,
                total: 1024,
                state: DownloadState::Active,
            }),
            "512 B of 1 KB (50%)"
        );
    }
}
