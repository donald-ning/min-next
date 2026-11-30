//! Shell construction, state accessors and workspace persistence.

use crate::Shell;
use crate::palette::palette_matches;
use crate::suggestions::CustomBang;
use crate::types::*;
use browser_engine::TabId;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{Action, App, Context, Window};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use storage::{ClosedTab, WorkspaceTab, WorkspaceTask};
use storage::{Storage, Workspace};

impl Shell {
    pub(crate) fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        commands: Rc<CommandQueue>,
        wake: futures::channel::mpsc::UnboundedSender<()>,
        storage: Option<Storage>,
        workspace: Option<Workspace>,
        engine_error: Option<String>,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Search or enter address"));
        let subscription = cx.subscribe(&input, |shell, _, event: &InputEvent, cx| match event {
            InputEvent::PressEnter { .. } => {
                let text = shell.input.read(cx).value().to_string();
                shell.press_enter(&text, cx);
            }
            InputEvent::Change => {
                shell.query = shell.input.read(cx).value().to_string();
                shell.suggest_index = None;
                shell.calculator_copied = false;
                shell.hovered_place = None;
                shell.bookmark_edit = None;
                shell.request_instant(cx);
                shell.request_remote_suggestions(cx);
                cx.notify();
            }
            _ => {}
        });

        let task_search =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search tasks and tabs"));
        let task_subscription = cx.subscribe(&task_search, |shell, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                shell.task_query = shell.task_search.read(cx).value().to_string();
                cx.notify();
            }
        });
        let palette_input = cx.new(|cx| InputState::new(window, cx).placeholder("Type a command"));
        let palette_subscription = cx.subscribe(
            &palette_input,
            |shell, _, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    shell.palette_query = shell.palette_input.read(cx).value().to_string();
                    shell.palette_selected = 0;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    let matches = palette_matches(&shell.palette_query);
                    shell.palette_pending = matches
                        .get(shell.palette_selected)
                        .map(|(command, _, _)| *command);
                    cx.notify();
                }
                _ => {}
            },
        );
        let rename_input = cx.new(|cx| InputState::new(window, cx));
        let rename_subscription =
            cx.subscribe(&rename_input, |shell, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    shell.commit_rename(cx);
                }
            });

        let bang_input = cx
            .new(|cx| InputState::new(window, cx).placeholder("!phrase https://example.com/?q=%s"));
        let bang_subscription = cx.subscribe(&bang_input, |shell, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                shell.pending_add_bang = true;
                cx.notify();
            }
        });

        let tag_input = cx.new(|cx| InputState::new(window, cx).placeholder("Add tag"));
        let tag_subscription = cx.subscribe(&tag_input, |shell, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                shell.pending_add_tag = true;
                cx.notify();
            }
        });

        crate::theme::apply(window, cx);
        let appearance_subscription = window.observe_window_appearance(crate::theme::apply);

        let find_input = cx.new(|cx| InputState::new(window, cx).placeholder("Search in Page"));
        let find_subscription =
            cx.subscribe(
                &find_input,
                |shell, _, event: &InputEvent, cx| match event {
                    InputEvent::Change => {
                        shell.find_query = shell.find_input.read(cx).value().to_string();
                        if shell.find_open {
                            if shell.find_query.is_empty() {
                                shell.find_matches = 0;
                                shell.find_active = 0;
                                shell.push_stop_find(false);
                            } else {
                                shell.push_find(true, true);
                            }
                        }
                        cx.notify();
                    }
                    InputEvent::PressEnter { shift, .. } if shell.find_open => {
                        shell.push_find(!shift, false);
                    }
                    _ => {}
                },
            );

        let restored_session = workspace
            .as_ref()
            .is_some_and(|workspace| !workspace.tasks.is_empty());
        let search_engine = storage
            .as_ref()
            .and_then(|storage| storage.get_setting("search_engine").ok().flatten())
            .map(|value| crate::search_engine::SearchEngine::from_setting(&value))
            .unwrap_or(crate::search_engine::SearchEngine::DuckDuckGo);
        let startup_tab_option = storage
            .as_ref()
            .and_then(|storage| storage.get_setting("startup_tab_option").ok().flatten())
            .and_then(|value| value.parse::<u8>().ok())
            .unwrap_or(2);
        let (mut tasks, mut selected, mut next_tab_id, mut next_task_id) = match workspace {
            Some(workspace) if !workspace.tasks.is_empty() => {
                let mut max_tab: TabId = 1;
                let mut max_task: TaskId = 1;
                let mut tasks = Vec::with_capacity(workspace.tasks.len());
                let now = now_epoch();
                for stored in workspace.tasks {
                    max_task = max_task.max(stored.id);
                    let fallback_activity = if stored.created_at > 0 {
                        stored.created_at
                    } else {
                        now
                    };
                    let mut tabs: Vec<TabInfo> = stored
                        .tabs
                        .into_iter()
                        .map(|tab| {
                            max_tab = max_tab.max(tab.id);
                            let mut info = TabInfo::new(tab.id, &tab.url);
                            if !tab.title.is_empty() {
                                info.title = tab.title;
                            }
                            info.private = tab.private;
                            info.last_activity = if tab.last_activity > 0 {
                                tab.last_activity
                            } else {
                                fallback_activity
                            };
                            info
                        })
                        .collect();
                    if tabs.is_empty() {
                        let id = max_tab + 1;
                        max_tab = id;
                        tabs.push(TabInfo::new(id, ""));
                    }
                    let active = stored
                        .active_tab_id
                        .and_then(|id| tabs.iter().position(|tab| tab.id == id))
                        .unwrap_or(0);
                    tasks.push(Task {
                        id: stored.id,
                        name: stored.name,
                        tabs,
                        active,
                        collapsed: stored.collapsed,
                        created_at: stored.created_at,
                        drop_hint: None,
                        closed: stored
                            .closed
                            .into_iter()
                            .map(|closed| (closed.url, closed.title))
                            .collect(),
                    });
                }
                let selected = workspace
                    .selected_task_id
                    .and_then(|id| tasks.iter().position(|task| task.id == id))
                    .unwrap_or(0);
                // Min `tasks.isCollapsed`: a task idle for a week renders
                // collapsed; the selected task always opens.
                for (index, task) in tasks.iter_mut().enumerate() {
                    if index == selected {
                        continue;
                    }
                    let activities: Vec<i64> =
                        task.tabs.iter().map(|tab| tab.last_activity).collect();
                    if crate::min_rules::task_stale(
                        crate::min_rules::task_last_activity(&activities),
                        now,
                    ) {
                        task.collapsed = true;
                    }
                }
                (tasks, selected, max_tab + 1, max_task + 1)
            }
            _ => (
                vec![Task::new(1, "Task 1".into(), TabInfo::new(1, ""))],
                0,
                2,
                2,
            ),
        };

        // Min `startupTabOption`: 1 reopens, 2 keeps old tabs in the
        // background (default), 3 discards them.
        match crate::min_rules::startup_plan(startup_tab_option, restored_session) {
            crate::min_rules::StartupPlan::Fresh | crate::min_rules::StartupPlan::Reopen => {}
            crate::min_rules::StartupPlan::KeepOld => {
                let task_id = next_task_id;
                let tab_id = next_tab_id;
                next_task_id += 1;
                next_tab_id += 1;
                let name = format!("Task {}", tasks.len() + 1);
                tasks.push(Task::new(task_id, name, TabInfo::new(tab_id, "")));
                selected = tasks.len() - 1;
            }
            crate::min_rules::StartupPlan::DiscardOld => {
                tasks = vec![Task::new(1, "Task 1".into(), TabInfo::new(1, ""))];
                selected = 0;
                next_tab_id = 2;
                next_task_id = 2;
            }
        }

        let record_history = storage
            .as_ref()
            .and_then(|storage| storage.get_setting("record_history").ok().flatten())
            .map(|value| value != "false")
            .unwrap_or(true);
        let show_tab_dividers = storage
            .as_ref()
            .and_then(|storage| {
                storage
                    .get_setting("show_divider_between_tabs")
                    .ok()
                    .flatten()
            })
            .map(|value| value == "true")
            .unwrap_or(false);
        let history_entries = storage
            .as_ref()
            .and_then(|storage| storage.visit_count().ok())
            .unwrap_or(0);
        let new_tab_sites = storage
            .as_ref()
            .and_then(|storage| storage.top_sites(8).ok())
            .unwrap_or_default();
        let passwords_never_save = storage
            .as_ref()
            .and_then(|storage| {
                storage
                    .get_setting("passwords_never_save_domains")
                    .ok()
                    .flatten()
            })
            .and_then(|json| serde_json::from_str::<Vec<String>>(&json).ok())
            .unwrap_or_default();
        let custom_bangs = storage
            .as_ref()
            .and_then(|storage| storage.get_setting("custom_bangs").ok().flatten())
            .and_then(|json| serde_json::from_str::<Vec<CustomBang>>(&json).ok())
            .unwrap_or_default();
        let bang_counts = storage
            .as_ref()
            .and_then(|storage| storage.get_setting("bang_counts").ok().flatten())
            .and_then(|json| serde_json::from_str::<BTreeMap<String, u32>>(&json).ok())
            .unwrap_or_default();

        let initial_tab = tasks[selected].tabs[tasks[selected].active].id;
        let initial_url = tasks[selected].tabs[tasks[selected].active].url.clone();
        // A blank tab opens straight into the address editor, like Min's new tab.
        let start_in_editor = initial_url.is_empty() || initial_url == "about:blank";
        let content_focus = cx.focus_handle();
        commands.push(Command::Activate { tab: initial_tab });
        commands.push(Command::Navigate {
            tab: initial_tab,
            url: if initial_url.is_empty() {
                "about:blank".into()
            } else {
                initial_url.clone()
            },
        });

        let bookmark_tag_options = storage
            .as_ref()
            .and_then(|storage| storage.all_tags().ok())
            .map(|tags| tags.into_iter().map(|(tag, _)| tag).collect())
            .unwrap_or_default();
        let shell = Self {
            tasks,
            selected,
            next_task_id,
            next_tab_id,
            overlay: false,
            engine_error,
            wake,
            calculator_copied: false,
            menu_open: false,
            palette_open: false,
            settings_open: false,
            record_history,
            startup_tab_option,
            search_engine,
            show_tab_dividers,
            fade_tick: std::time::Instant::now(),
            faded_tabs: Vec::new(),
            zoom_hint: None,
            suggest_index: None,
            last_download_completed: None,
            history_entries,
            new_tab_sites,
            favicons: BTreeMap::new(),
            favicon_pending: BTreeSet::new(),
            favicon_failed: BTreeMap::new(),
            palette_query: String::new(),
            palette_selected: 0,
            palette_pending: None,
            focus_mode: false,
            focus_warning: false,
            task_query: String::new(),
            renaming: None,
            mode: if start_in_editor {
                Mode::Search
            } else {
                Mode::Tabs
            },
            query: if start_in_editor {
                initial_url
            } else {
                String::new()
            },
            instant: None,
            instant_query: String::new(),
            instant_generation: 0,
            reader_tabs: std::collections::BTreeSet::new(),
            downloads: Vec::new(),
            downloads_open: false,
            bookmark_edit: None,
            bookmark_tag_options,
            place_cache: None,
            places_revision: 0,
            tag_input,
            pending_add_tag: false,
            pending_focus_input: false,
            passwords: Vec::new(),
            passwords_never_save,
            passwords_open: false,
            remote_suggestions: Vec::new(),
            remote_query: String::new(),
            remote_generation: 0,
            hovered_tab: None,
            hovered_place: None,
            place_scroll: gpui_kit::ScrollHandle::new(),
            find_open: false,
            find_query: String::new(),
            find_matches: 0,
            find_active: 0,
            find_tab: None,
            custom_bangs,
            bang_counts,
            pending_fill: None,
            pending_bang: None,
            pending_arg_bang: None,
            pending_add_bang: false,
            last_wheel_close: None,
            storage,
            persisted_signature: None,
            signature_buf: String::new(),
            input,
            task_search,
            rename_input,
            palette_input,
            bang_input,
            find_input,
            content_focus,
            commands,
            _input_subscription: subscription,
            _task_subscription: task_subscription,
            _rename_subscription: rename_subscription,
            _palette_subscription: palette_subscription,
            _bang_subscription: bang_subscription,
            _find_subscription: find_subscription,
            _tag_subscription: tag_subscription,
            _appearance_subscription: appearance_subscription,
        };
        if start_in_editor {
            shell.input.update(cx, |state, cx| state.focus(window, cx));
        }
        register_actions(cx, window);
        shell
    }

    /// Hands keyboard focus to the page or to a GPUI editor. CEF keeps the
    /// native view as first responder, so GPUI text fields must take it away.
    pub(crate) fn set_page_focus(&mut self, focused: bool) {
        let tab = self.active_tab().id;
        self.commands.push(Command::SetPageFocus { tab, focused });
    }

    /// Keeps key bindings dispatching while no text field owns focus. Key
    /// bindings are matched against the focused node; with no focus at all
    /// `⌘` keys sit in GPUI's pending-input queue until the next key arrives.
    pub(crate) fn focus_content(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.content_focus.focus(window, cx);
    }

    pub(crate) fn task(&self) -> &Task {
        &self.tasks[self.selected]
    }

    pub(crate) fn task_mut(&mut self) -> &mut Task {
        &mut self.tasks[self.selected]
    }

    pub(crate) fn tabs(&self) -> &[TabInfo] {
        &self.task().tabs
    }

    pub(crate) fn active_index(&self) -> usize {
        self.task().active
    }

    pub(crate) fn active_tab(&self) -> &TabInfo {
        &self.task().tabs[self.task().active]
    }

    pub(crate) fn tab_zoom_factor(&self, id: TabId) -> f64 {
        self.tasks
            .iter()
            .flat_map(|task| &task.tabs)
            .find(|tab| tab.id == id)
            .map(|tab| tab.zoom)
            .unwrap_or(1.0)
    }

    pub(crate) fn set_input(&self, window: &mut Window, cx: &mut Context<Self>, text: &str) {
        self.input
            .update(cx, |state, cx| state.set_value(text, window, cx));
    }

    /// Cheap structural signature used to skip redundant workspace writes.
    /// Reuses `signature_buf`: this runs twice a second, but only allocates on
    /// growth, not per call.
    pub(crate) fn workspace_signature(&mut self) {
        use std::fmt::Write as _;

        let mut signature = std::mem::take(&mut self.signature_buf);
        signature.clear();
        let _ = write!(signature, "{};", self.tasks[self.selected].id);
        for task in &self.tasks {
            let _ = write!(
                signature,
                "{}:{}:{}:{}|",
                task.id, task.name, task.tabs[task.active].id, task.collapsed
            );
            for tab in &task.tabs {
                let _ = write!(
                    signature,
                    "{}:{}:{}:{}:{}|",
                    tab.id, tab.url, tab.title, tab.private, tab.last_activity
                );
            }
            for (url, title) in &task.closed {
                let _ = write!(signature, "closed:{url}:{title}|");
            }
            signature.push('#');
        }
        self.signature_buf = signature;
    }

    /// Drops cached place rows after any history/bookmark mutation.
    pub(crate) fn invalidate_places(&mut self) {
        self.places_revision = self.places_revision.wrapping_add(1);
    }

    /// Longest nap before a timed UI state expires: zoom pill, download auto-hide, tab fade.
    pub(crate) fn next_wait(&self) -> Option<std::time::Duration> {
        let zoom = self.zoom_hint.map(|(_, shown)| {
            std::time::Duration::from_millis(crate::types::ZOOM_HINT_MS)
                .saturating_sub(shown.elapsed())
        });
        let downloads = if self.downloads_open && self.active_downloads() == 0 {
            self.last_download_completed.map(|done| {
                std::time::Duration::from_secs(crate::downloads::DOWNLOAD_AUTO_HIDE_SECS)
                    .saturating_sub(done.elapsed())
            })
        } else {
            None
        };
        let fade = self
            .tabs()
            .iter()
            .enumerate()
            .any(|(index, _)| index != self.active_index())
            .then(|| {
                std::time::Duration::from_millis(7500).saturating_sub(self.fade_tick.elapsed())
            });
        [zoom, downloads, fade].into_iter().flatten().min()
    }

    /// Writes the task workspace when the structure, URLs or titles changed.
    pub(crate) fn persist_if_changed(&mut self) {
        if self.storage.is_none() {
            return;
        }
        self.workspace_signature();
        if self.persisted_signature.as_deref() == Some(self.signature_buf.as_str()) {
            return;
        }
        let workspace = Workspace {
            tasks: self
                .tasks
                .iter()
                .map(|task| WorkspaceTask {
                    id: task.id,
                    name: task.name.clone(),
                    tabs: task
                        .tabs
                        .iter()
                        .map(|tab| WorkspaceTab {
                            id: tab.id,
                            url: tab.url.clone(),
                            title: tab.title.clone(),
                            private: tab.private,
                            last_activity: tab.last_activity,
                        })
                        .collect(),
                    active_tab_id: Some(task.tabs[task.active].id),
                    collapsed: task.collapsed,
                    created_at: task.created_at,
                    closed: task
                        .closed
                        .iter()
                        .map(|(url, title)| ClosedTab {
                            url: url.clone(),
                            title: title.clone(),
                        })
                        .collect(),
                })
                .collect(),
            selected_task_id: Some(self.tasks[self.selected].id),
        };
        if let Some(storage) = self.storage.as_mut() {
            match storage.save_workspace(&workspace) {
                Ok(()) => self.persisted_signature = Some(self.signature_buf.clone()),
                Err(error) => tracing::debug!("workspace save: {error}"),
            }
        }
    }
}

/// Registers the shell's actions as application-wide listeners.
///
/// Key bindings are matched against the whole keymap, but actions dispatch
/// along the focused node's path. The root's focus node only exists in frames
/// that painted it, so after a frame that skipped the root (toggling focus mode
/// was enough) every shortcut fell through to a path without handlers. Global
/// listeners run for every matched binding regardless of that path.
fn register_actions(cx: &mut Context<Shell>, window: &mut Window) {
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
