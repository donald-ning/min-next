//! Shell construction, state accessors and workspace persistence.

use crate::Shell;
use crate::palette::palette_matches;
use crate::suggestions::CustomBang;
use crate::types::*;
use browser_engine::TabId;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Window};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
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
                shell.place_selected = None;
                shell.panel_selected = None;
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

        let tag_rename_input = cx.new(|cx| InputState::new(window, cx).placeholder("Tag name"));
        let tag_rename_subscription =
            cx.subscribe(&tag_rename_input, |shell, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    shell.commit_tag_rename(cx);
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
        let mut shell = Self {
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
            palette_scroll: gpui_kit::ScrollHandle::new(),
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
            bookmark_urls: BTreeSet::new(),
            place_cache: None,
            places_revision: 0,
            tag_input,
            tag_rename: None,
            tag_rename_input,
            status_message: None,
            pending_add_tag: false,
            pending_focus_input: false,
            passwords: Vec::new(),
            passwords_never_save,
            passwords_open: false,
            remote_suggestions: Vec::new(),
            remote_query: String::new(),
            remote_generation: 0,
            hovered_tab: None,
            closing_tabs: Vec::new(),
            hovered_place: None,
            place_selected: None,
            panel_selected: None,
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
            _tag_rename_subscription: tag_rename_subscription,
            _appearance_subscription: appearance_subscription,
        };
        if start_in_editor {
            shell.input.update(cx, |state, cx| state.focus(window, cx));
        }
        shell.refresh_bookmark_urls();
        crate::shell_actions::register_actions(cx, window);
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
}

impl Shell {
    /// Shows a transient status line shared by the bookmark bar, settings and
    /// the password panel.
    pub(crate) fn set_status(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.status_message = Some((text.into(), std::time::Instant::now()));
        cx.notify();
    }

    pub(crate) fn expire_status(&mut self, cx: &mut Context<Self>) {
        if self
            .status_message
            .as_ref()
            .is_some_and(|(_, shown)| shown.elapsed().as_millis() >= UI_STATUS_MS as u128)
        {
            self.status_message = None;
            cx.notify();
        }
    }
}
