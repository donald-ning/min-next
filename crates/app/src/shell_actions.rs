//! Global action listeners for the shell.

use crate::Shell;
use crate::types::*;
use gpui_kit::{Action, App, Context, Window};

/// Registers the shell's actions as application-wide listeners.
///
/// Key bindings are matched against the whole keymap, but actions dispatch
/// along the focused node's path. The root's focus node only exists in frames
/// that painted it, so after a frame that skipped the root (toggling focus mode
/// was enough) every shortcut fell through to a path without handlers. Global
/// listeners run for every matched binding regardless of that path.
pub(crate) fn register_actions(cx: &mut Context<Shell>, window: &mut Window) {
    use crate::{
        CloseAllTabs, CloseTab, CloseWindow, CmdEnter, CopyPageUrl, DuplicateTab, FindInPage,
        FocusLocation, GoBack, GoForward, MoveTabLeft, MoveTabRight, NewPrivateTab, NewTab,
        NewTask, NextTab, NextTask, OpenPalette, OpenSettings, PaletteDown, PaletteUp, PlaceView,
        PrevTab, PrevTask, QuitApp, ReloadIgnoringCache, ReloadPage, RestoreTab, SelectFirstTab,
        SelectLastTab, SelectTab1, SelectTab2, SelectTab3, SelectTab4, SelectTab5, SelectTab6,
        SelectTab7, SelectTab8, SelectTask1, SelectTask2, SelectTask3, SelectTask4, SelectTask5,
        SelectTask6, SelectTask7, SelectTask8, SelectTask9, ShowBookmarks, ShowHistory, ShowMenu,
        StopOrDismiss, ToggleBookmark, ToggleDownloads, ToggleFocusMode, ToggleFullscreen,
        ToggleReaderView, ToggleTasks, ZoomIn, ZoomOut, ZoomReset,
    };

    on_action::<NewTab>(cx, window, |shell, window, cx| shell.new_tab(window, cx));
    on_action::<CloseTab>(cx, window, |shell, window, cx| {
        let index = shell.active_index();
        shell.close_tab(index, window, cx);
    });
    on_action::<FocusLocation>(cx, window, |shell, window, cx| {
        shell.focus_location(window, cx)
    });
    on_action::<StopOrDismiss>(cx, window, |shell, _window, cx| shell.stop_or_dismiss(cx));
    on_action::<GoBack>(cx, window, |shell, _window, cx| shell.go_back(cx));
    on_action::<GoForward>(cx, window, |shell, _window, cx| shell.go_forward(cx));
    on_action::<ReloadPage>(cx, window, |shell, _window, cx| shell.reload(cx));
    on_action::<NextTab>(cx, window, |shell, window, cx| shell.next_tab(window, cx));
    on_action::<PrevTab>(cx, window, |shell, window, cx| shell.prev_tab(window, cx));
    on_action::<RestoreTab>(cx, window, |shell, window, cx| {
        shell.restore_tab(window, cx)
    });
    on_action::<SelectFirstTab>(cx, window, |shell, window, cx| {
        shell.select_first(window, cx)
    });
    on_action::<SelectLastTab>(cx, window, |shell, window, cx| {
        shell.select_last(window, cx)
    });
    on_action::<SelectTab1>(cx, window, |shell, window, cx| {
        shell.activate(0, window, cx)
    });
    on_action::<SelectTab2>(cx, window, |shell, window, cx| {
        shell.activate(1, window, cx)
    });
    on_action::<SelectTab3>(cx, window, |shell, window, cx| {
        shell.activate(2, window, cx)
    });
    on_action::<SelectTab4>(cx, window, |shell, window, cx| {
        shell.activate(3, window, cx)
    });
    on_action::<SelectTab5>(cx, window, |shell, window, cx| {
        shell.activate(4, window, cx)
    });
    on_action::<SelectTab6>(cx, window, |shell, window, cx| {
        shell.activate(5, window, cx)
    });
    on_action::<SelectTab7>(cx, window, |shell, window, cx| {
        shell.activate(6, window, cx)
    });
    on_action::<SelectTab8>(cx, window, |shell, window, cx| {
        shell.activate(7, window, cx)
    });
    on_action::<MoveTabLeft>(cx, window, |shell, _window, cx| shell.move_tab_left(cx));
    on_action::<MoveTabRight>(cx, window, |shell, _window, cx| shell.move_tab_right(cx));
    on_action::<NewTask>(cx, window, |shell, window, cx| shell.new_task(window, cx));
    on_action::<NewPrivateTab>(cx, window, |shell, window, cx| {
        shell.new_private_tab(window, cx)
    });
    on_action::<ToggleTasks>(cx, window, |shell, window, cx| {
        shell.toggle_overlay(window, cx)
    });
    on_action::<NextTask>(cx, window, |shell, window, cx| shell.next_task(window, cx));
    on_action::<PrevTask>(cx, window, |shell, window, cx| shell.prev_task(window, cx));
    on_action::<ToggleBookmark>(cx, window, |shell, _window, cx| shell.toggle_bookmark(cx));
    on_action::<ShowBookmarks>(cx, window, |shell, window, cx| {
        shell.open_place_view(PlaceView::Bookmarks, window, cx)
    });
    on_action::<ShowHistory>(cx, window, |shell, window, cx| {
        shell.open_place_view(PlaceView::History, window, cx)
    });
    on_action::<FindInPage>(cx, window, |shell, window, cx| shell.open_find(window, cx));
    on_action::<ZoomIn>(cx, window, |shell, _window, cx| {
        shell.zoom_tab(ZOOM_STEP, cx)
    });
    on_action::<ZoomOut>(cx, window, |shell, _window, cx| {
        shell.zoom_tab(-ZOOM_STEP, cx)
    });
    on_action::<ZoomReset>(cx, window, |shell, _window, cx| shell.reset_zoom(cx));
    on_action::<OpenPalette>(cx, window, |shell, window, cx| {
        shell.open_palette(window, cx)
    });
    on_action::<OpenSettings>(cx, window, |shell, _window, cx| shell.open_settings(cx));
    on_action::<ToggleFocusMode>(cx, window, |shell, _window, cx| {
        let enabled = !shell.focus_mode;
        shell.set_focus_mode(enabled, cx);
    });
    on_action::<QuitApp>(cx, window, |_shell, _window, cx| cx.quit());
    on_action::<CmdEnter>(cx, window, |shell, window, cx| shell.cmd_enter(window, cx));
    on_action::<SelectTask1>(cx, window, |shell, window, cx| {
        shell.select_task_number(1, window, cx)
    });
    on_action::<SelectTask2>(cx, window, |shell, window, cx| {
        shell.select_task_number(2, window, cx)
    });
    on_action::<SelectTask3>(cx, window, |shell, window, cx| {
        shell.select_task_number(3, window, cx)
    });
    on_action::<SelectTask4>(cx, window, |shell, window, cx| {
        shell.select_task_number(4, window, cx)
    });
    on_action::<SelectTask5>(cx, window, |shell, window, cx| {
        shell.select_task_number(5, window, cx)
    });
    on_action::<SelectTask6>(cx, window, |shell, window, cx| {
        shell.select_task_number(6, window, cx)
    });
    on_action::<SelectTask7>(cx, window, |shell, window, cx| {
        shell.select_task_number(7, window, cx)
    });
    on_action::<SelectTask8>(cx, window, |shell, window, cx| {
        shell.select_task_number(8, window, cx)
    });
    on_action::<SelectTask9>(cx, window, |shell, window, cx| {
        shell.select_task_number(9, window, cx)
    });
    on_action::<DuplicateTab>(cx, window, |shell, window, cx| {
        shell.duplicate_tab(window, cx)
    });
    on_action::<CloseAllTabs>(cx, window, |shell, window, cx| {
        shell.close_all_tabs(window, cx)
    });
    on_action::<CopyPageUrl>(cx, window, |shell, _window, cx| shell.copy_page_url(cx));
    on_action::<ShowMenu>(cx, window, |shell, _window, cx| shell.toggle_menu(cx));
    on_action::<ReloadIgnoringCache>(cx, window, |shell, _window, cx| {
        shell.reload_ignoring_cache(cx)
    });
    on_action::<CloseWindow>(cx, window, |_shell, _window, cx| {
        // GPUI's `remove_window` trips an AppKit touch-bar observer exception on
        // the last window, so the single-window app quits instead.
        tracing::debug!("window: close (last window)");
        cx.quit();
    });
    on_action::<ToggleReaderView>(cx, window, |shell, _window, cx| shell.toggle_reader(cx));
    on_action::<ToggleDownloads>(cx, window, |shell, _window, cx| shell.toggle_downloads(cx));
    on_action::<PaletteUp>(cx, window, |shell, _window, cx| shell.palette_move(-1, cx));
    on_action::<PaletteDown>(cx, window, |shell, _window, cx| shell.palette_move(1, cx));
    on_action::<ToggleFullscreen>(cx, window, |_shell, window, _cx| {
        tracing::debug!("window: toggle fullscreen");
        window.toggle_fullscreen();
    });
}

fn on_action<A>(
    cx: &mut Context<Shell>,
    window: &mut Window,
    handler: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
) where
    A: Action + 'static,
{
    let shell = cx.weak_entity();
    let window_handle = window.window_handle();
    let handler = std::rc::Rc::new(handler);
    // Global listeners run inside the window update that dispatched the key,
    // and re-entering that window is not allowed; run on the next foreground
    // turn instead.
    App::on_action(cx, move |_: &A, cx| {
        let shell = shell.clone();
        let handler = handler.clone();
        cx.spawn(async move |cx| {
            let _ = window_handle.update(cx, |_root, window, cx| {
                let _ = shell.update(cx, |shell, cx| handler(shell, window, cx));
            });
        })
        .detach();
    });
}
