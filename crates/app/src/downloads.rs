//! Downloads: event tracking, the title-bar indicator and the dropdown panel.
//!
//! Min shows a bottom download bar; the GPUI chrome has no bottom strip (the
//! CEF view owns the page area), so this build uses a title-bar indicator with
//! the same information in a right-aligned panel.

use crate::Shell;
use crate::types::*;
use browser_engine::DownloadEvent;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, ExternalDragPayload, FontWeight, div, px, rgb};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DownloadState {
    Active,
    Paused,
    Done,
    Failed,
}

/// Min hides the download bar 120 s after the last completion when nothing is
/// still progressing.
pub(crate) const DOWNLOAD_AUTO_HIDE_SECS: u64 = 120;

pub(crate) fn downloads_auto_hide(
    last_completed: Option<std::time::Instant>,
    now: std::time::Instant,
    any_active: bool,
) -> bool {
    if any_active {
        return false;
    }
    last_completed.is_some_and(|done| {
        now.saturating_duration_since(done).as_secs() >= DOWNLOAD_AUTO_HIDE_SECS
    })
}

/// Min's download state machine: finished/canceled are terminal, pause toggles
/// only between active and paused.
pub(crate) fn next_download_state(
    current: DownloadState,
    complete: bool,
    canceled: bool,
    interrupted: bool,
    paused: bool,
) -> DownloadState {
    if matches!(current, DownloadState::Done | DownloadState::Failed) {
        return current;
    }
    if complete {
        return DownloadState::Done;
    }
    if canceled || interrupted {
        return DownloadState::Failed;
    }
    if paused {
        DownloadState::Paused
    } else {
        DownloadState::Active
    }
}

#[cfg(test)]
mod state_tests {
    use super::*;

    #[test]
    fn download_panel_auto_hides_after_two_minutes() {
        let now = std::time::Instant::now();
        assert!(!downloads_auto_hide(None, now, false));
        assert!(!downloads_auto_hide(
            Some(now - std::time::Duration::from_secs(119)),
            now,
            false
        ));
        assert!(downloads_auto_hide(
            Some(now - std::time::Duration::from_secs(120)),
            now,
            false
        ));
        assert!(!downloads_auto_hide(
            Some(now - std::time::Duration::from_secs(300)),
            now,
            true
        ));
    }

    #[test]
    fn pause_and_resume_toggle_only_active_states() {
        assert_eq!(
            next_download_state(DownloadState::Active, false, false, false, true),
            DownloadState::Paused
        );
        assert_eq!(
            next_download_state(DownloadState::Paused, false, false, false, false),
            DownloadState::Active
        );
    }

    #[test]
    fn terminal_states_never_revive() {
        assert_eq!(
            next_download_state(DownloadState::Done, false, false, false, true),
            DownloadState::Done
        );
        assert_eq!(
            next_download_state(DownloadState::Failed, false, false, false, false),
            DownloadState::Failed
        );
        assert_eq!(
            next_download_state(DownloadState::Paused, true, false, false, false),
            DownloadState::Done
        );
        assert_eq!(
            next_download_state(DownloadState::Active, false, true, false, false),
            DownloadState::Failed
        );
        assert_eq!(
            next_download_state(DownloadState::Active, false, false, true, false),
            DownloadState::Failed
        );
    }
}

/// A completed download being dragged out of the window.
pub(crate) struct DownloadDrag {
    path: String,
    name: String,
}

/// Min's `onItemDragged`: hand the file to the platform as a real file drag so
/// Finder and other apps accept it.
pub(crate) fn file_drag_payload(path: &str) -> ExternalDragPayload {
    ExternalDragPayload::Files(gpui_kit::FileDragPaths::new([(
        std::path::PathBuf::from(path),
        false,
    )]))
}

/// Copies a completed download to a user-chosen destination.
pub(crate) fn copy_download(source: &str, destination: &str) -> std::io::Result<()> {
    std::fs::copy(source, destination).map(|_| ())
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
            entry.state = next_download_state(
                entry.state,
                event.complete,
                event.canceled,
                event.interrupted,
                event.paused,
            );
        } else {
            tracing::info!("download: {} -> {}", name, event.file);
            self.downloads.push(DownloadEntry {
                file: event.file,
                name: name.clone(),
                received: event.received,
                total: event.total,
                state: next_download_state(
                    DownloadState::Active,
                    event.complete,
                    event.canceled,
                    event.interrupted,
                    event.paused,
                ),
            });
            self.downloads_open = true;
        }
        if event.complete {
            tracing::info!("download: completed {name}");
            self.last_download_completed = Some(std::time::Instant::now());
        }
    }

    /// Min's 120 s auto-hide leaves finished entries in place; the panel
    /// reappears on the next download.
    pub(crate) fn expire_download_panel(&mut self, cx: &mut Context<Self>) {
        if self.downloads_open
            && downloads_auto_hide(
                self.last_download_completed,
                std::time::Instant::now(),
                self.active_downloads() > 0,
            )
        {
            self.downloads_open = false;
            cx.notify();
        }
    }

    pub(crate) fn active_downloads(&self) -> usize {
        self.downloads
            .iter()
            .filter(|entry| matches!(entry.state, DownloadState::Active | DownloadState::Paused))
            .count()
    }

    pub(crate) fn control_download(
        &mut self,
        file: &str,
        action: DownloadAction,
        cx: &mut Context<Self>,
    ) {
        self.commands.push(Command::ControlDownload {
            file: file.to_string(),
            action,
        });
        cx.notify();
    }

    pub(crate) fn toggle_downloads(&mut self, cx: &mut Context<Self>) {
        self.downloads_open = !self.downloads_open;
        self.menu_open = false;
        self.mode = Mode::Tabs;
        self.query.clear();
        if !self.downloads_open {
            // Min removes finished items when the bar hides.
            self.downloads.retain(|entry| {
                matches!(entry.state, DownloadState::Active | DownloadState::Paused)
            });
        }
        cx.notify();
    }

    fn close_downloads(&mut self, cx: &mut Context<Self>) {
        self.downloads_open = false;
        self.downloads
            .retain(|entry| matches!(entry.state, DownloadState::Active | DownloadState::Paused));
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

fn download_status(entry: &DownloadEntry) -> String {
    match entry.state {
        DownloadState::Done => "Completed".to_string(),
        DownloadState::Failed => "Failed".to_string(),
        DownloadState::Paused => "Paused".to_string(),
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
    fn save_as_copies_the_download() {
        let dir = std::env::temp_dir().join(format!("min-next-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.bin");
        let destination = dir.join("copy.bin");
        std::fs::write(&source, b"payload").unwrap();

        copy_download(source.to_str().unwrap(), destination.to_str().unwrap()).unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"payload");
        assert!(
            copy_download(
                source.to_str().unwrap(),
                dir.join("missing-dir/x.bin").to_str().unwrap()
            )
            .is_err()
        );

        let _ = std::fs::remove_file(&source);
        let _ = std::fs::remove_file(&destination);
        let _ = std::fs::remove_dir(&dir);
    }

    #[test]
    fn drag_payload_offers_the_file_path() {
        match file_drag_payload("/tmp/report.pdf") {
            ExternalDragPayload::Files(paths) => assert_eq!(
                paths.entries(),
                &[(std::path::PathBuf::from("/tmp/report.pdf"), false)]
            ),
        }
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
