//! ⋯ menu, focus mode, blocked-action notice and the native menu bar.

use crate::Shell;
use crate::chrome::menu_row;
use crate::types::*;
use crate::{
    CloseTab, CloseWindow, FindInPage, FocusLocation, NewPrivateTab, NewTab, NewTask, OpenPalette,
    OpenSettings, QuitApp, ReloadPage, ShowBookmarks, ShowHistory, ToggleBookmark, ToggleDownloads,
    ToggleFocusMode, ToggleFullscreen, ToggleReaderView, ToggleTasks, ZoomIn, ZoomOut, ZoomReset,
};
use gpui_kit::FontWeight;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Menu, MenuItem, div, px, rgb, rgba};

/// Native macOS menu bar (dispatched through the same actions as key bindings).
pub(crate) fn build_menus(focus_mode: bool) -> Vec<Menu> {
    vec![
        Menu::new("Min Next").items([
            MenuItem::action("Settings…", OpenSettings),
            MenuItem::separator(),
            MenuItem::action("Quit Min Next", QuitApp),
        ]),
        Menu::new("File").items([
            MenuItem::action("New Tab", NewTab),
            MenuItem::action("New Private Tab", NewPrivateTab),
            MenuItem::action("New Task", NewTask),
            MenuItem::action("Open Location", FocusLocation),
            MenuItem::separator(),
            MenuItem::action("Bookmark This Page", ToggleBookmark),
            MenuItem::action("Bookmarks", ShowBookmarks),
            MenuItem::action("History", ShowHistory),
            MenuItem::action("Reload", ReloadPage),
            MenuItem::action("Close Tab", CloseTab),
            MenuItem::action("Close Window", CloseWindow),
            MenuItem::separator(),
            MenuItem::action("Downloads", ToggleDownloads),
            MenuItem::action("Command Palette", OpenPalette),
            MenuItem::action("Settings…", OpenSettings),
        ]),
        Menu::new("Edit").items([MenuItem::action("Find", FindInPage)]),
        Menu::new("View").items([
            MenuItem::action("Task Sheet", ToggleTasks),
            MenuItem::separator(),
            MenuItem::action("Zoom In", ZoomIn),
            MenuItem::action("Zoom Out", ZoomOut),
            MenuItem::action("Actual Size", ZoomReset),
            MenuItem::separator(),
            MenuItem::action("Reader View", ToggleReaderView),
            MenuItem::action("Focus Mode", ToggleFocusMode).checked(focus_mode),
            MenuItem::separator(),
            MenuItem::action("Toggle Full Screen", ToggleFullscreen),
        ]),
    ]
}

impl Shell {
    pub(crate) fn blocked_in_focus(&mut self, cx: &mut Context<Self>) -> bool {
        if self.focus_mode {
            tracing::debug!("focus mode: blocked an action");
            self.focus_warning = true;
            cx.notify();
            true
        } else {
            false
        }
    }

    pub(crate) fn toggle_menu(&mut self, cx: &mut Context<Self>) {
        self.menu_open = !self.menu_open;
        if self.menu_open {
            self.mode = Mode::Tabs;
            self.query.clear();
            self.overlay = false;
            self.focus_warning = false;
        }
        cx.notify();
    }

    pub(crate) fn set_focus_mode(&mut self, enabled: bool, cx: &mut Context<Self>) {
        tracing::debug!("focus mode: {enabled}");
        self.focus_mode = enabled;
        cx.set_menus(build_menus(enabled));
        self.menu_open = false;
        if enabled {
            self.overlay = false;
            self.mode = Mode::Tabs;
            self.query.clear();
            // Min's entering dialog (`showFocusModeDialog1`): explain the rules
            // the first time the mode becomes active.
            self.focus_warning = true;
        }
        cx.notify();
    }

    pub(crate) fn menu_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.menu_open {
            return None;
        }
        let focus_check = if self.focus_mode { "✓" } else { "" };
        let bookmarked = self
            .storage
            .as_ref()
            .and_then(|storage| storage.is_bookmarked(&self.active_tab().url).ok())
            .unwrap_or(false);
        let bookmark_label = if bookmarked {
            "Remove Bookmark"
        } else {
            "Bookmark This Page"
        };
        let rows: Vec<AnyElement> = vec![
            menu_row("menu-new-tab", "New Tab", "⌘T")
                .on_click(cx.listener(|shell, _, window, cx| {
                    shell.menu_open = false;
                    shell.new_tab(window, cx);
                }))
                .into_any_element(),
            menu_row("menu-new-private-tab", "New Private Tab", "⇧⌘P")
                .on_click(cx.listener(|shell, _, window, cx| {
                    shell.menu_open = false;
                    shell.new_private_tab(window, cx);
                }))
                .into_any_element(),
            menu_row("menu-new-task", "New Task", "⌘N")
                .on_click(cx.listener(|shell, _, window, cx| {
                    shell.menu_open = false;
                    shell.new_task(window, cx);
                }))
                .into_any_element(),
            menu_row("menu-reload", "Reload", "⌘R")
                .on_click(cx.listener(|shell, _, _window, cx| {
                    shell.menu_open = false;
                    shell.reload(cx);
                }))
                .into_any_element(),
            menu_row("menu-bookmark", bookmark_label, "⌘D")
                .on_click(cx.listener(|shell, _, _window, cx| {
                    shell.menu_open = false;
                    shell.toggle_bookmark(cx);
                }))
                .into_any_element(),
            menu_row("menu-palette", "Command Palette", "⌘E")
                .on_click(cx.listener(|shell, _, window, cx| {
                    shell.menu_open = false;
                    shell.open_palette(window, cx);
                }))
                .into_any_element(),
            menu_row("menu-settings", "Settings…", "⌘,")
                .on_click(cx.listener(|shell, _, _window, cx| {
                    shell.menu_open = false;
                    shell.open_settings(cx);
                }))
                .into_any_element(),
            menu_row("menu-focus", "Focus Mode", focus_check)
                .on_click(cx.listener(|shell, _, _window, cx| {
                    let enabled = !shell.focus_mode;
                    shell.set_focus_mode(enabled, cx);
                }))
                .into_any_element(),
            menu_row("menu-downloads", "Downloads", "⇧⌘J")
                .on_click(cx.listener(|shell, _, _window, cx| {
                    shell.toggle_downloads(cx);
                }))
                .into_any_element(),
            menu_row("menu-quit", "Quit Min Next", "⌘Q")
                .on_click(cx.listener(|shell, _, _window, cx| {
                    shell.menu_open = false;
                    cx.quit();
                }))
                .into_any_element(),
        ];

        Some(
            div()
                .id("menu-panel")
                .absolute()
                .top(px(TITLEBAR_HEIGHT))
                .right(px(4.))
                .w(px(236.))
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

    pub(crate) fn focus_warning_modal(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.focus_warning {
            return None;
        }
        Some(
            div()
                .id("focus-warning")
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
                        .w(px(380.))
                        .rounded(px(12.))
                        .bg(rgb(page_bg()))
                        .border_1()
                        .border_color(rgb(border()))
                        .p(px(20.))
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("You're in Focus Mode.")
                        )
                        .child(
                            div().text_size(px(14.)).text_color(rgb(text_dim())).child(
                                "In focus mode, you can't create new tabs or switch tasks. Uncheck Focus Mode in the View menu to leave it.",
                            ),
                        )
                        .child(
                            div()
                                .id("focus-ok")
                                .cursor_pointer()
                                .mt(px(4.))
                                .h(px(32.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(6.))
                                .bg(rgb(subtle_bg()))
                                .hover(|style| style.bg(rgb(subtle_hover())))
                                .text_size(px(14.))
                                .on_click(cx.listener(|shell, _, _window, cx| {
                                    shell.focus_warning = false;
                                    cx.notify();
                                }))
                                .child("OK"),
                        ),
                )
                .into_any_element(),
        )
    }
}
