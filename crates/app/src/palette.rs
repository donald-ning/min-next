//! Command palette: catalog, filtering, execution and panel.

use crate::Shell;
use crate::suggestions::{PlaceView, bang_autocomplete, next_place_row, parse_place_view};
use crate::types::*;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Sizable, Size};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div, px, rgb};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PaletteCommand {
    NewTab,
    NewPrivateTab,
    NewTask,
    Bookmark,
    ShowBookmarks,
    ShowHistory,
    Find,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Reload,
    CloseTab,
    ToggleFocus,
    ReaderView,
    Downloads,
    Passwords,
    Fullscreen,
    TaskSheet,
    NextTask,
    PrevTask,
    NextTab,
    PrevTab,
    Quit,
}

/// `(command, label, action)`: the third field is the action name in
/// `keymap_spec`, so the shortcut column is derived and cannot drift. An
/// empty action means the command has no key binding.
const PALETTE: &[(PaletteCommand, &str, &str)] = &[
    (PaletteCommand::NewTab, "New Tab", "NewTab"),
    (
        PaletteCommand::NewPrivateTab,
        "New Private Tab",
        "NewPrivateTab",
    ),
    (PaletteCommand::NewTask, "New Task", "NewTask"),
    (PaletteCommand::CloseTab, "Close Tab", "CloseTab"),
    (
        PaletteCommand::Bookmark,
        "Bookmark This Page",
        "ToggleBookmark",
    ),
    (
        PaletteCommand::ShowBookmarks,
        "Show Bookmarks",
        "ShowBookmarks",
    ),
    (PaletteCommand::ShowHistory, "Show History", "ShowHistory"),
    (PaletteCommand::Find, "Find in Page", "FindInPage"),
    (PaletteCommand::ZoomIn, "Zoom In", "ZoomIn"),
    (PaletteCommand::ZoomOut, "Zoom Out", "ZoomOut"),
    (PaletteCommand::ZoomReset, "Actual Size", "ZoomReset"),
    (PaletteCommand::Reload, "Reload", "ReloadPage"),
    (PaletteCommand::TaskSheet, "Open Task Sheet", "ToggleTasks"),
    (
        PaletteCommand::ToggleFocus,
        "Toggle Focus Mode",
        "ToggleFocusMode",
    ),
    (
        PaletteCommand::ReaderView,
        "Toggle Reader View",
        "ToggleReaderView",
    ),
    (PaletteCommand::Downloads, "Downloads", "ToggleDownloads"),
    (PaletteCommand::Passwords, "Saved Passwords", ""),
    (
        PaletteCommand::Fullscreen,
        "Toggle Full Screen",
        "ToggleFullscreen",
    ),
    (PaletteCommand::NextTask, "Next Task", "NextTask"),
    (PaletteCommand::PrevTask, "Previous Task", "PrevTask"),
    (PaletteCommand::NextTab, "Next Tab", "NextTab"),
    (PaletteCommand::PrevTab, "Previous Tab", "PrevTab"),
    (PaletteCommand::Quit, "Quit Min Next", "QuitApp"),
];

fn palette_label(command: PaletteCommand) -> &'static str {
    PALETTE
        .iter()
        .find(|(entry, _, _)| *entry == command)
        .map(|(_, label, _)| *label)
        .unwrap_or("?")
}

/// Arrow-key movement with wraparound (the palette is a short list).
pub(crate) fn move_selection(current: usize, len: usize, delta: isize) -> usize {
    if len == 0 {
        return 0;
    }
    let len = len as isize;
    let current = (current.min(len as usize - 1)) as isize;
    (((current + delta) % len + len) % len) as usize
}

/// Min `keyboardNavigationHelper.moveFocus` for the suggestion list: with no
/// current item, either arrow focuses the first one; then it wraps.
pub(crate) fn next_suggestion(current: Option<usize>, len: usize, delta: isize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    Some(current.map_or(0, |index| move_selection(index, len, delta)))
}

pub(crate) fn palette_matches(query: &str) -> Vec<(PaletteCommand, &'static str, &'static str)> {
    let needle = query.trim().to_lowercase();
    PALETTE
        .iter()
        .copied()
        .filter(|(_, label, _)| needle.is_empty() || label.to_lowercase().contains(&needle))
        .collect()
}

impl Shell {
    pub(crate) fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_find(cx);
        if self.palette_open {
            self.close_palette(cx);
            return;
        }
        self.palette_open = true;
        self.palette_selected = 0;
        self.set_page_focus(false);
        self.palette_query.clear();
        self.palette_input
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.palette_input
            .update(cx, |state, cx| state.focus(window, cx));
        self.menu_open = false;
        self.overlay = false;
        self.mode = Mode::Tabs;
        self.query.clear();
        cx.notify();
    }

    pub(crate) fn close_palette(&mut self, cx: &mut Context<Self>) {
        if self.palette_open {
            self.palette_open = false;
            self.palette_query.clear();
            self.palette_selected = 0;
            self.set_page_focus(true);
            cx.notify();
        }
    }

    /// Up/Down while the palette is open; ignored everywhere else.
    pub(crate) fn palette_move(&mut self, delta: isize, cx: &mut Context<Self>) {
        if !self.palette_open {
            if self.mode == Mode::Search {
                // Places views own Up/Down: the visible rows are not
                // suggestions, so moving `suggest_index` would be invisible
                // and Enter would open the wrong row.
                if let Some((view, filter)) = parse_place_view(&self.query) {
                    let rows = self.cached_place_rows(view, &filter);
                    self.place_selected = next_place_row(&rows, self.place_selected, delta);
                    if let Some(index) = self.place_selected {
                        self.place_scroll.scroll_to_item(index);
                    }
                    cx.notify();
                    return;
                }
                // The bang and task panels replace the result list while
                // they are visible, so they own the arrows too.
                let bangs =
                    bang_autocomplete(&self.query, &self.custom_bangs, &self.bang_counts, 8);
                if !bangs.is_empty() {
                    self.panel_selected = next_suggestion(self.panel_selected, bangs.len(), delta);
                    cx.notify();
                    return;
                }
                if let Some((_, rows, create, _)) = self.task_bang_options() {
                    let len = rows.len() + usize::from(create);
                    self.panel_selected = next_suggestion(self.panel_selected, len, delta);
                    cx.notify();
                    return;
                }
                let query = self.query.trim().to_string();
                // A visible instant card occupies index 0.
                let offset = usize::from(self.current_instant(&query).is_some());
                let len = self.suggestions_for(&query).len() + offset;
                self.suggest_index = next_suggestion(self.suggest_index, len, delta);
                tracing::debug!(
                    "suggest: {:?} q={:?} len={len} index={:?}",
                    self.mode,
                    self.query,
                    self.suggest_index
                );
                cx.notify();
            }
            return;
        }
        let len = palette_matches(&self.palette_query).len();
        if len == 0 {
            return;
        }
        self.palette_selected = move_selection(self.palette_selected, len, delta);
        self.palette_scroll.scroll_to_item(self.palette_selected);
        cx.notify();
    }

    pub(crate) fn run_palette(
        &mut self,
        command: PaletteCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.palette_open = false;
        self.palette_query.clear();
        self.palette_selected = 0;
        tracing::debug!("palette: run {}", palette_label(command));
        match command {
            PaletteCommand::NewTab => self.new_tab(window, cx),
            PaletteCommand::NewPrivateTab => self.new_private_tab(window, cx),
            PaletteCommand::NewTask => self.new_task(window, cx),
            PaletteCommand::Bookmark => self.toggle_bookmark(cx),
            PaletteCommand::ShowBookmarks => self.open_place_view(PlaceView::Bookmarks, window, cx),
            PaletteCommand::ShowHistory => self.open_place_view(PlaceView::History, window, cx),
            PaletteCommand::Find => self.open_find(window, cx),
            PaletteCommand::ZoomIn => self.zoom_tab(ZOOM_STEP, cx),
            PaletteCommand::ZoomOut => self.zoom_tab(-ZOOM_STEP, cx),
            PaletteCommand::ZoomReset => self.reset_zoom(cx),
            PaletteCommand::Reload => self.reload(cx),
            PaletteCommand::CloseTab => {
                let index = self.active_index();
                self.close_tab(index, window, cx);
            }
            PaletteCommand::ToggleFocus => {
                let enabled = !self.focus_mode;
                self.set_focus_mode(enabled, cx);
            }
            PaletteCommand::ReaderView => self.toggle_reader(cx),
            PaletteCommand::Downloads => self.toggle_downloads(cx),
            PaletteCommand::Passwords => self.toggle_passwords(cx),
            PaletteCommand::Fullscreen => window.toggle_fullscreen(),
            PaletteCommand::TaskSheet => self.toggle_overlay(window, cx),
            PaletteCommand::NextTask => self.next_task(window, cx),
            PaletteCommand::PrevTask => self.prev_task(window, cx),
            PaletteCommand::NextTab => self.next_tab(window, cx),
            PaletteCommand::PrevTab => self.prev_tab(window, cx),
            PaletteCommand::Quit => cx.quit(),
        }
        cx.notify();
    }

    pub(crate) fn palette_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.palette_open {
            return None;
        }
        let matches = palette_matches(&self.palette_query);
        let rows: Vec<AnyElement> = matches
            .into_iter()
            .enumerate()
            .map(|(index, (command, label, action))| {
                let shortcut = crate::keymap_spec::shortcut_for(action);
                let selected = index == self.palette_selected;
                let mut row = div()
                    .id(label)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(34.))
                    .px(px(10.))
                    .rounded(px(5.))
                    .text_size(px(14.))
                    .hover(|style| style.bg(rgb(hover_bg())))
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.run_palette(command, window, cx)
                    }))
                    .child(label)
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(text_dim()))
                            .child(shortcut),
                    );
                if selected {
                    row = row.bg(rgb(hover_bg()));
                }
                row.into_any_element()
            })
            .collect();
        let body = if rows.is_empty() {
            vec![
                div()
                    .h(px(34.))
                    .flex()
                    .items_center()
                    .px(px(10.))
                    .text_size(px(13.))
                    .text_color(rgb(text_dim()))
                    .child("No matching commands")
                    .into_any_element(),
            ]
        } else {
            rows
        };

        Some(
            div()
                .id("palette")
                .absolute()
                .top(px(64.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(
                    div()
                        .w(px(520.))
                        .rounded(px(10.))
                        .bg(rgb(page_bg()))
                        .border_1()
                        .border_color(rgb(border()))
                        .p(px(8.))
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .occlude()
                        .child(
                            div()
                                .h(px(36.))
                                .flex()
                                .items_center()
                                .rounded(px(6.))
                                .bg(rgb(subtle_bg()))
                                .px(px(10.))
                                .child(
                                    Input::new(&self.palette_input)
                                        .appearance(false)
                                        .bordered(false)
                                        .with_size(Size::Medium),
                                ),
                        )
                        .child(
                            div()
                                .id("palette-rows")
                                .max_h(px(420.))
                                .overflow_y_scroll()
                                .track_scroll(&self.palette_scroll)
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .children(body),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrow_selection_wraps_and_clamps() {
        assert_eq!(move_selection(0, 3, 1), 1);
        assert_eq!(move_selection(2, 3, 1), 0);
        assert_eq!(move_selection(0, 3, -1), 2);
        assert_eq!(move_selection(7, 3, 0), 2);
        assert_eq!(move_selection(0, 0, 1), 0);
    }

    #[test]
    fn suggestion_selection_starts_at_the_first_item_then_wraps() {
        assert_eq!(next_suggestion(None, 3, 1), Some(0));
        assert_eq!(next_suggestion(None, 3, -1), Some(0));
        assert_eq!(next_suggestion(Some(0), 3, -1), Some(2));
        assert_eq!(next_suggestion(Some(2), 3, 1), Some(0));
        assert_eq!(next_suggestion(Some(1), 3, 1), Some(2));
        assert_eq!(next_suggestion(None, 0, 1), None);
    }

    #[test]
    fn palette_shortcuts_come_from_the_keymap() {
        for (_command, label, action) in PALETTE {
            let shortcut = crate::keymap_spec::shortcut_for(action);
            if action.is_empty() {
                assert!(shortcut.is_empty(), "{label} should have no shortcut");
            } else {
                assert!(!shortcut.is_empty(), "{label} has no binding for {action}");
            }
        }
        assert_eq!(crate::keymap_spec::shortcut_for("NewTab"), "⌘T");
        assert_eq!(crate::keymap_spec::shortcut_for("NewPrivateTab"), "⇧⌘P");
        assert_eq!(crate::keymap_spec::shortcut_for("NextTab"), "⌃⇥");
        assert_eq!(crate::keymap_spec::shortcut_for("PrevTab"), "⌃⇧⇥");
        assert_eq!(crate::keymap_spec::shortcut_for("ToggleFullscreen"), "⌃⌘F");
        assert_eq!(crate::keymap_spec::shortcut_for("ToggleFocusMode"), "⇧⌘F");
        assert_eq!(crate::keymap_spec::shortcut_for("ZoomOut"), "⌘-");
    }
}
