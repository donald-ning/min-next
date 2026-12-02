//! Address/search editor: Enter handling, bangs, navigation commits.

use crate::Shell;
use crate::suggestions::BangCommand;
use crate::suggestions::{
    BangMatch, BangMatchAction, BangResolution, CustomBang, PlaceView, parse_place_view,
    place_rows, resolve_bang,
};
use crate::types::*;
use gpui_kit::{Context, Window};

impl Shell {
    /// Min `completeSearchbar` / `followLink` share Cmd+Enter.
    pub(crate) fn cmd_enter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.find_open {
            self.follow_find_link(cx);
            return;
        }
        if self.mode != Mode::Search {
            return;
        }
        let text = self.input.read(cx).value().to_string();
        if text.trim().is_empty() {
            return;
        }
        let target = crate::suggestions::complete(&text);
        self.commit_location(&target, cx);
        let _ = window;
    }

    /// Min's custom-bang `fn`: Enter inside a places view opens the first match
    /// (`historyViewer.js` / `bookmarkManager.js`); a bare phrase appends the
    /// space Min needs before the argument. Everything else goes through the
    /// bang resolution first, then the normal URL/search behaviour.
    pub(crate) fn press_enter(&mut self, text: &str, cx: &mut Context<Self>) {
        // A focused row in the `!` autocomplete or `!task` panel wins; the
        // panels replace the result list while they are visible.
        if self.mode == Mode::Search
            && !self.palette_open
            && let Some(index) = self.panel_selected
        {
            let matches = crate::suggestions::bang_autocomplete(
                &self.query,
                &self.custom_bangs,
                &self.bang_counts,
                8,
            );
            if let Some(row) = matches.get(index).cloned() {
                self.panel_selected = None;
                self.bump_bang(&row.phrase);
                match row.action {
                    crate::suggestions::BangMatchAction::Run(command) => {
                        self.mode = Mode::Tabs;
                        self.query.clear();
                        self.hovered_place = None;
                        self.pending_bang = Some(command);
                    }
                    crate::suggestions::BangMatchAction::Fill => {
                        self.pending_fill = Some(format!("{} ", row.phrase));
                    }
                }
                cx.notify();
                return;
            }
            if let Some((command, rows, create, rest)) = self.task_bang_options() {
                self.panel_selected = None;
                let arg = rows
                    .get(index)
                    .map(|(task_index, _)| format!("{}", task_index + 1))
                    .or_else(|| create.then_some(rest));
                if let Some(arg) = arg {
                    self.mode = Mode::Tabs;
                    self.query.clear();
                    self.hovered_place = None;
                    self.pending_arg_bang = Some((command, arg));
                }
                cx.notify();
                return;
            }
        }
        // Min's keyboardNavigationHelper: Enter opens the focused result.
        if self.mode == Mode::Search
            && !self.palette_open
            && let Some(index) = self.suggest_index
        {
            let query = text.trim().to_string();
            let instant = self.current_instant(&query).cloned();
            let offset = usize::from(instant.is_some());
            if offset == 1
                && index == 0
                && let Some(answer) = instant
            {
                self.suggest_index = None;
                self.commit_location(&answer.url, cx);
                return;
            }
            if let Some(suggestion) = self
                .suggestions_for(&query)
                .get(index.saturating_sub(offset))
                .cloned()
            {
                self.suggest_index = None;
                if suggestion.kind == crate::suggestions::SuggestionKind::Calculator {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(suggestion.title));
                } else if !suggestion.url.is_empty() {
                    self.commit_location(&suggestion.url, cx);
                }
                return;
            }
        }
        self.suggest_index = None;
        if let Some((view, filter)) = parse_place_view(text) {
            let phrase = match view {
                PlaceView::History => "!history",
                PlaceView::Bookmarks => "!bookmarks",
            };
            // A focused row wins even before a filter is typed: "!bookmarks"
            // plus Down/Enter must open that row instead of refilling the
            // phrase.
            let focused = self.place_selected.and_then(|index| {
                let storage = self.storage.as_ref()?;
                let rows = place_rows(view, storage, &filter, PLACE_VIEW_LIMIT, now_epoch());
                rows.get(index)
                    .filter(|row| row.heading.is_none())
                    .map(|row| row.url.clone())
            });
            if let Some(url) = focused {
                self.place_selected = None;
                self.commit_location(&url, cx);
                return;
            }
            if filter.is_empty() {
                self.bump_bang(phrase);
                self.pending_fill = Some(format!("{phrase} "));
                cx.notify();
                return;
            }
            // No focused row: the newest entry, like Min's
            // keyboardNavigationHelper.
            let newest = {
                let Some(storage) = self.storage.as_ref() else {
                    return;
                };
                let rows = place_rows(view, storage, &filter, PLACE_VIEW_LIMIT, now_epoch());
                rows.iter()
                    .find(|row| row.heading.is_none())
                    .map(|row| row.url.clone())
            };
            if let Some(url) = newest {
                self.commit_location(&url, cx);
            }
            return;
        }
        match resolve_bang(text, &self.custom_bangs) {
            Some(BangResolution::Run(command)) => {
                let phrase = text.split_whitespace().next().unwrap_or_default();
                self.bump_bang(phrase);
                self.mode = Mode::Tabs;
                self.query.clear();
                self.hovered_place = None;
                self.pending_bang = Some(command);
                cx.notify();
            }
            Some(BangResolution::RunArg(command, arg)) => {
                let phrase = text.split_whitespace().next().unwrap_or_default();
                self.bump_bang(phrase);
                self.mode = Mode::Tabs;
                self.query.clear();
                self.hovered_place = None;
                self.pending_arg_bang = Some((command, arg));
                cx.notify();
            }
            Some(BangResolution::Fill(phrase)) => {
                self.bump_bang(phrase.trim());
                self.pending_fill = Some(phrase);
                cx.notify();
            }
            Some(BangResolution::Navigate(url)) => {
                let phrase = text.split_whitespace().next().unwrap_or_default();
                self.bump_bang(phrase);
                self.commit_location(&url, cx);
            }
            None => self.commit_location(text, cx),
        }
    }

    pub(crate) fn bump_bang(&mut self, phrase: &str) {
        let phrase = phrase.trim();
        if phrase.is_empty() {
            return;
        }
        let entry = self.bang_counts.entry(phrase.to_string()).or_insert(0);
        *entry = entry.saturating_add(1);
        // Min decays counts past 100 so long-lived profiles stay bounded
        // (`bangsPlugin.js`).
        if *entry > 100 {
            for value in self.bang_counts.values_mut() {
                *value = ((*value as f32) * 0.8) as u32;
            }
            self.bang_counts.retain(|_, value| *value >= 2);
        }
        self.save_bang_counts();
    }

    pub(crate) fn save_bang_counts(&self) {
        let Some(storage) = &self.storage else {
            return;
        };
        let Ok(json) = serde_json::to_string(&self.bang_counts) else {
            return;
        };
        if let Err(error) = storage.set_setting("bang_counts", &json) {
            tracing::debug!("bang counts save: {error}");
        }
    }

    pub(crate) fn save_custom_bangs(&self) {
        let Some(storage) = &self.storage else {
            return;
        };
        let Ok(json) = serde_json::to_string(&self.custom_bangs) else {
            return;
        };
        if let Err(error) = storage.set_setting("custom_bangs", &json) {
            tracing::debug!("custom bangs save: {error}");
        }
    }

    /// Fills the editor from the pump (Input handlers have no window).
    pub(crate) fn apply_fill(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        tracing::debug!("editor: filled {text:?}");
        self.overlay = false;
        self.mode = Mode::Search;
        self.set_page_focus(false);
        window.blur(cx);
        self.query = text.to_string();
        self.suggest_index = None;
        self.hovered_place = None;
        self.panel_selected = None;
        self.set_input(window, cx, text);
        self.input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn run_bang_match(
        &mut self,
        row: BangMatch,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.bump_bang(&row.phrase);
        match row.action {
            BangMatchAction::Run(command) => {
                self.mode = Mode::Tabs;
                self.query.clear();
                self.hovered_place = None;
                self.run_bang_command(command, window, cx);
            }
            BangMatchAction::Fill => {
                let text = format!("{} ", row.phrase);
                self.apply_fill(&text, window, cx);
            }
        }
    }

    pub(crate) fn run_bang_command(
        &mut self,
        command: BangCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match command {
            BangCommand::Back => self.go_back(cx),
            BangCommand::Forward => self.go_forward(cx),
            BangCommand::NewTask => self.new_task(window, cx),
            BangCommand::AddBookmark => self.add_bookmark(cx),
            BangCommand::ClearHistory => self.clear_history(cx),
            BangCommand::Settings => self.open_settings(cx),
            BangCommand::ShowHistory => self.open_place_view(PlaceView::History, window, cx),
            BangCommand::ShowBookmarks => self.open_place_view(PlaceView::Bookmarks, window, cx),
            BangCommand::SwitchTask
            | BangCommand::MoveToTask
            | BangCommand::CloseTask
            | BangCommand::NameTask => self.run_arg_bang(command, "", window, cx),
        }
    }

    pub(crate) fn add_bookmark(&mut self, cx: &mut Context<Self>) {
        self.add_bookmark_with_tags(&[], cx);
    }

    /// `!addbookmark tag1 tag2` (Min's custom bang) merges tags into the
    /// current page's bookmark.
    pub(crate) fn add_bookmark_with_tags(&mut self, tags: &[String], cx: &mut Context<Self>) {
        let url = self.active_tab().url.clone();
        if url.is_empty() || url == "about:blank" {
            return;
        }
        let title = self.active_tab().title.clone();
        if let Some(storage) = &self.storage
            && let Err(error) = storage.add_bookmark(&url, &title, tags)
        {
            tracing::debug!("bookmark add: {error}");
        }
        self.invalidate_places();
        self.refresh_tag_options();
        cx.notify();
    }

    pub(crate) fn add_custom_bang(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.bang_input.read(cx).value().to_string();
        let mut parts = text.trim().splitn(2, char::is_whitespace);
        let phrase = parts
            .next()
            .unwrap_or_default()
            .trim_start_matches('!')
            .to_string();
        let redirect = parts.next().unwrap_or_default().trim().to_string();
        let bang = CustomBang {
            snippet: phrase.clone(),
            phrase,
            redirect,
        };
        if !bang.is_valid() {
            tracing::debug!("custom bang rejected: {text}");
            return;
        }
        if let Some(existing) = self
            .custom_bangs
            .iter_mut()
            .find(|entry| entry.phrase == bang.phrase)
        {
            *existing = bang;
        } else {
            self.custom_bangs.push(bang);
        }
        self.save_custom_bangs();
        self.bang_input
            .update(cx, |state, cx| state.set_value("", window, cx));
        cx.notify();
    }

    pub(crate) fn remove_custom_bang(&mut self, phrase: &str, cx: &mut Context<Self>) {
        self.custom_bangs.retain(|bang| bang.phrase != phrase);
        self.save_custom_bangs();
        cx.notify();
    }

    pub(crate) fn commit_location(&mut self, text: &str, cx: &mut Context<Self>) {
        self.close_find(cx);
        let url = crate::suggestions::normalize_with(text, self.search_engine);
        let index = self.active_index();
        let tab = self.tabs()[index].id;
        {
            let task = self.task_mut();
            let tab_info = &mut task.tabs[index];
            tab_info.url = url.clone();
            tab_info.is_loading = true;
        }
        self.commands.push(Command::Navigate {
            tab,
            url: url.clone(),
        });
        self.mode = Mode::Tabs;
        self.query.clear();
        self.calculator_copied = false;
        self.hovered_place = None;
        self.place_selected = None;
        self.panel_selected = None;
        self.bookmark_edit = None;
        self.set_page_focus(true);
        cx.notify();
    }

    pub(crate) fn focus_location(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        tracing::debug!("editor: open location");
        self.close_find(cx);
        self.set_page_focus(false);
        window.blur(cx);
        let url = self.active_tab().url.clone();
        self.overlay = false;
        self.mode = Mode::Search;
        self.query = url.clone();
        self.set_input(window, cx, &url);
        self.input.update(cx, |state, cx| {
            state.focus(window, cx);
            state.select_all(window, cx);
        });
        cx.notify();
    }

    pub(crate) fn dismiss_search(&mut self, cx: &mut Context<Self>) {
        if self.mode == Mode::Search {
            self.mode = Mode::Tabs;
            self.query.clear();
            self.place_selected = None;
            self.panel_selected = None;
            self.tag_rename = None;
            self.bookmark_edit = None;
            self.set_page_focus(true);
            cx.notify();
        }
    }

    /// Esc: close the editor, otherwise stop the page load (Min default keymap).
    pub(crate) fn stop_or_dismiss(&mut self, cx: &mut Context<Self>) {
        if self.settings_open {
            self.close_settings(cx);
            return;
        }
        if self.focus_warning {
            self.focus_warning = false;
            cx.notify();
            return;
        }
        if self.menu_open {
            self.menu_open = false;
            cx.notify();
            return;
        }
        if self.palette_open {
            self.close_palette(cx);
            return;
        }
        if self.tag_rename.is_some() {
            self.cancel_tag_rename(cx);
            return;
        }
        if self.bookmark_edit.is_some() {
            self.close_bookmark_editor(cx);
            return;
        }
        if self.passwords_open {
            self.close_passwords(cx);
            return;
        }
        if self.find_open {
            self.close_find(cx);
            return;
        }
        if self.renaming.is_some() {
            self.renaming = None;
            cx.notify();
            return;
        }
        if self.overlay {
            self.overlay = false;
            self.task_query.clear();
            cx.notify();
            return;
        }
        if self.mode == Mode::Search {
            self.dismiss_search(cx);
            return;
        }
        let index = self.active_index();
        let tab = self.tabs()[index].id;
        self.task_mut().tabs[index].is_loading = false;
        self.commands.push(Command::Stop { tab });
        cx.notify();
    }
}
