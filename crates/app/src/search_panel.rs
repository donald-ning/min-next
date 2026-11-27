//! Address/search suggestion panel, bangs autocomplete and places views.

use crate::Shell;
use crate::suggestions::*;
use crate::types::*;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div, px, rgb};
use gpui_kit::{ClipboardItem, FontWeight};

impl Shell {
    pub(crate) fn remove_place_entry(
        &mut self,
        view: PlaceView,
        url: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(storage) = &self.storage {
            let result = match view {
                PlaceView::History => storage.remove_history(url).map(|_| ()),
                PlaceView::Bookmarks => storage.remove_bookmark(url).map(|_| ()),
            };
            if let Err(error) = result {
                tracing::debug!("places delete: {error}");
            }
        }
        self.history_entries = self
            .storage
            .as_ref()
            .and_then(|storage| storage.visit_count().ok())
            .unwrap_or(0);
        self.hovered_place = None;
        cx.notify();
    }

    /// Min's `showHistory` / `showBookmarks` shortcuts and menu items put the
    /// phrase into the editor without selecting it (`tabEditor.show(tab, text)`).
    pub(crate) fn open_place_view(
        &mut self,
        view: PlaceView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_find(cx);
        let phrase = match view {
            PlaceView::History => "!history ",
            PlaceView::Bookmarks => "!bookmarks ",
        };
        self.overlay = false;
        self.mode = Mode::Search;
        self.query = phrase.to_string();
        self.hovered_place = None;
        self.bookmark_edit = None;
        self.set_page_focus(false);
        window.blur(cx);
        self.set_input(window, cx, phrase);
        self.input.update(cx, |state, cx| state.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn search_overlay(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.mode != Mode::Search {
            return None;
        }
        if let Some((view, filter)) = parse_place_view(&self.query) {
            return self.place_view_panel(view, &filter, cx);
        }
        if let Some(panel) = self.bang_autocomplete_panel(cx) {
            return Some(panel);
        }
        if let Some(panel) = self.task_bang_panel(cx) {
            return Some(panel);
        }
        let query = self.query.trim().to_string();
        let empty = query.is_empty();
        // A recognized `!phrase` suppresses the "search the web" row; Min's
        // bangs section owns the results for those inputs.
        let bang_mode = resolve_bang(&query, &self.custom_bangs).is_some();

        let open_tabs: Vec<Suggestion> = self
            .tabs()
            .iter()
            .filter(|tab| !tab.private && !tab.url.is_empty() && tab.url != "about:blank")
            .map(|tab| Suggestion {
                title: tab.title.clone(),
                url: tab.url.clone(),
                kind: SuggestionKind::OpenTab,
            })
            .collect();
        let calculator_plugin = CalculatorPlugin;
        let history_plugin = HistoryPlugin {
            storage: self.storage.as_ref(),
        };
        let bookmark_plugin = BookmarkPlugin {
            storage: self.storage.as_ref(),
        };
        let tabs_plugin = OpenTabsPlugin { tabs: &open_tabs };
        let top_sites_plugin = TopSitesPlugin {
            sites: &self.new_tab_sites,
        };
        let bang_plugin = BangPlugin;
        let custom_bang_plugin = CustomBangPlugin {
            custom: &self.custom_bangs,
        };
        let search_plugin = SearchPlugin {
            engine: self.search_engine,
        };
        let plugins: Vec<&dyn SuggestionPlugin> = vec![
            &calculator_plugin,
            &history_plugin,
            &bookmark_plugin,
            &top_sites_plugin,
            &tabs_plugin,
            &bang_plugin,
            &custom_bang_plugin,
        ];
        let limit = if empty { 5 } else { 6 };
        let mut results = collect(&plugins, &query, limit);
        if !bang_mode {
            // Min shows remote completions only while the other plugins have
            // produced at most three rows.
            if results.len() <= 3 {
                for text in self.current_remote_suggestions(&query).iter().take(3) {
                    let url = crate::suggestions::normalize_with(text, self.search_engine);
                    if results.iter().any(|existing| existing.url == url) {
                        continue;
                    }
                    results.push(Suggestion {
                        title: text.clone(),
                        url,
                        kind: SuggestionKind::Search,
                    });
                }
            }
            results.extend(search_plugin.suggestions(&query, 1));
            results.truncate(limit);
        }
        let instant = self.current_instant(&query).cloned();
        if results.is_empty() && instant.is_none() {
            return None;
        }

        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(answer) = instant {
            let url = answer.url.clone();
            rows.push(
                div()
                    .id("suggest-instant")
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .px(px(9.))
                    .py(px(8.))
                    .hover(|style| style.bg(rgb(hover_bg())))
                    .on_click(
                        cx.listener(move |shell, _, _window, cx| shell.commit_location(&url, cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(
                                div()
                                    .flex_1()
                                    .overflow_hidden()
                                    .text_size(px(15.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(answer.title),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(text_dim()))
                                    .child("Results from DuckDuckGo"),
                            ),
                    )
                    .child(
                        div()
                            .max_h(px(34.))
                            .overflow_hidden()
                            .text_size(px(13.))
                            .text_color(rgb(text_dim()))
                            .child(answer.description),
                    )
                    .into_any_element(),
            );
        }
        for (index, suggestion) in results.iter().enumerate() {
            let row = if suggestion.kind == SuggestionKind::Calculator {
                let copied = self.calculator_copied;
                div()
                    .id(("suggest-calc", index))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(40.))
                    .px(px(9.))
                    .hover(|style| style.bg(rgb(hover_bg())))
                    .on_click(cx.listener({
                        let title = suggestion.title.clone();
                        move |shell, _, _window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(title.clone()));
                            shell.calculator_copied = true;
                            cx.notify();
                        }
                    }))
                    .child(
                        div()
                            .w(px(16.))
                            .text_size(px(13.))
                            .text_color(rgb(text_dim()))
                            .child("="),
                    )
                    .child(div().text_size(px(15.)).child(suggestion.title.clone()))
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(rgb(text_dim()))
                            .child(if copied { "Copied!" } else { "Click to copy" }),
                    )
            } else if matches!(
                suggestion.kind,
                SuggestionKind::Search | SuggestionKind::Bang
            ) {
                div()
                    .id(("suggest-search", index))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(40.))
                    .px(px(9.))
                    .hover(|style| style.bg(rgb(hover_bg())))
                    .on_click(cx.listener({
                        let url = suggestion.url.clone();
                        move |shell, _, _window, cx| shell.commit_location(&url, cx)
                    }))
                    .child(
                        div()
                            .w(px(16.))
                            .text_size(px(13.))
                            .text_color(rgb(text_dim()))
                            .child("⌕"),
                    )
                    .child(div().text_size(px(15.)).child(suggestion.title.clone()))
            } else {
                let mut url_cell = div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .flex_1()
                    .min_w(px(0.))
                    .overflow_hidden();
                if suggestion.kind == SuggestionKind::Bookmark {
                    url_cell = url_cell.child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(text_dim()))
                            .child("★"),
                    );
                }
                url_cell = url_cell.child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(suggestion.url.clone()),
                );
                div()
                    .id(("suggest-place", index))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .h(px(40.))
                    .px(px(9.))
                    .hover(|style| style.bg(rgb(hover_bg())))
                    .on_click(cx.listener({
                        let url = suggestion.url.clone();
                        move |shell, _, _window, cx| shell.commit_location(&url, cx)
                    }))
                    .child(url_cell)
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(15.))
                            .text_color(rgb(text_dim()))
                            .child(suggestion.title.clone()),
                    )
            };
            rows.push(row.into_any_element());
        }

        if let Some(first) = results.iter().find(|suggestion| {
            matches!(
                suggestion.kind,
                SuggestionKind::History
                    | SuggestionKind::Bookmark
                    | SuggestionKind::OpenTab
                    | SuggestionKind::TopSite
            )
        }) {
            let title = if first.title.is_empty() {
                first.url.clone()
            } else {
                first.title.clone()
            };
            rows.push(
                div()
                    .id("suggest-preview")
                    .cursor_pointer()
                    .flex()
                    .gap(px(12.))
                    .px(px(9.))
                    .py(px(8.))
                    .hover(|style| style.bg(rgb(hover_bg())))
                    .on_click(cx.listener({
                        let url = first.url.clone();
                        move |shell, _, _window, cx| shell.commit_location(&url, cx)
                    }))
                    .child(
                        div()
                            .flex_none()
                            .w(px(60.))
                            .h(px(40.))
                            .rounded(px(4.))
                            .bg(rgb(selection_bg())),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .flex_1()
                            .min_w(px(0.))
                            .overflow_hidden()
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(rgb(text_dim()))
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(first.url.clone()),
                            ),
                    )
                    .into_any_element(),
            );
        }

        Some(
            div()
                .absolute()
                .top(px(TITLEBAR_HEIGHT))
                .left_0()
                .right_0()
                .bg(rgb(page_bg()))
                .border_b_1()
                .border_color(rgb(border()))
                .pt(px(4.))
                .pb(px(8.))
                .pl(px(52.))
                .pr(px(16.))
                .occlude()
                .children(rows)
                .into_any_element(),
        )
    }

    /// `!task` / `!movetotask` argument suggestions (`customBangs.js`'s
    /// `showSuggestions`): the other tasks with a name/number filter, plus a
    /// create row for `!movetotask <new name>`.
    pub(crate) fn task_bang_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let text = self.query.trim_start();
        let (phrase, rest) = match text.split_once(char::is_whitespace) {
            Some((phrase, rest)) => (phrase, rest.trim()),
            None => (text, ""),
        };
        let command = match phrase {
            "!task" => BangCommand::SwitchTask,
            "!movetotask" => BangCommand::MoveToTask,
            _ => return None,
        };
        let rows = self.matching_tasks(rest);
        let create = command == BangCommand::MoveToTask && !rest.is_empty() && rows.is_empty();
        if rows.is_empty() && !create {
            return None;
        }

        let mut children: Vec<AnyElement> = rows
            .into_iter()
            .enumerate()
            .map(|(index, (task_index, name))| {
                div()
                    .id(("task-bang", index))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(40.))
                    .px(px(9.))
                    .hover(|style| style.bg(rgb(hover_bg())))
                    .on_click(cx.listener(move |shell, _, window, cx| match command {
                        BangCommand::SwitchTask => shell.select_task(task_index, window, cx),
                        BangCommand::MoveToTask => shell.move_tab_to_task(task_index, window, cx),
                        _ => {}
                    }))
                    .child(
                        div()
                            .w(px(16.))
                            .text_size(px(13.))
                            .text_color(rgb(text_dim()))
                            .child("≡"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .text_size(px(15.))
                            .child(name),
                    )
                    .into_any_element()
            })
            .collect();

        if create {
            let name = rest.to_string();
            children.push(
                div()
                    .id("task-bang-create")
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(40.))
                    .px(px(9.))
                    .hover(|style| style.bg(rgb(hover_bg())))
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.move_active_tab_to_new_task(&name, window, cx)
                    }))
                    .child(
                        div()
                            .w(px(16.))
                            .text_size(px(13.))
                            .text_color(rgb(text_dim()))
                            .child("+"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .text_size(px(15.))
                            .child(format!("New task “{rest}”")),
                    )
                    .into_any_element(),
            );
        }

        Some(
            div()
                .absolute()
                .top(px(TITLEBAR_HEIGHT))
                .left_0()
                .right_0()
                .bg(rgb(page_bg()))
                .border_b_1()
                .border_color(rgb(border()))
                .pt(px(4.))
                .pb(px(8.))
                .pl(px(52.))
                .pr(px(16.))
                .occlude()
                .children(children)
                .into_any_element(),
        )
    }

    /// Min's `!` autocomplete (`bangsPlugin.js`): built-in search bangs, command
    /// bangs and custom bangs, most-used first.
    pub(crate) fn bang_autocomplete_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let matches = bang_autocomplete(&self.query, &self.custom_bangs, &self.bang_counts, 8);
        if matches.is_empty() {
            return None;
        }
        let rows: Vec<AnyElement> = matches
            .into_iter()
            .enumerate()
            .map(|(index, row)| {
                let phrase = row.phrase.clone();
                let title = row.title.clone();
                let clicked = row.clone();
                div()
                    .id(("bang-row", index))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(40.))
                    .px(px(9.))
                    .hover(|style| style.bg(rgb(hover_bg())))
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.run_bang_match(clicked.clone(), window, cx)
                    }))
                    .child(
                        div()
                            .w(px(16.))
                            .text_size(px(13.))
                            .text_color(rgb(text_dim()))
                            .child("!"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .text_size(px(15.))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(rgb(text_dim()))
                            .child(phrase),
                    )
                    .into_any_element()
            })
            .collect();
        Some(
            div()
                .absolute()
                .top(px(TITLEBAR_HEIGHT))
                .left_0()
                .right_0()
                .bg(rgb(page_bg()))
                .border_b_1()
                .border_color(rgb(border()))
                .pt(px(4.))
                .pb(px(8.))
                .pl(px(52.))
                .pr(px(16.))
                .occlude()
                .children(rows)
                .into_any_element(),
        )
    }

    /// Min's `!history` / `!bookmarks` lists (`historyViewer.js`,
    /// `bookmarkManager.js`): relative-date headings, title + URL rows, a hover
    /// delete button and click-to-open.
    pub(crate) fn place_view_panel(
        &mut self,
        view: PlaceView,
        filter: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (rows, marked) = {
            let storage = self.storage.as_ref()?;
            let rows = place_rows(view, storage, filter, PLACE_VIEW_LIMIT, now_epoch());
            let marked: Vec<bool> = match view {
                PlaceView::History => rows
                    .iter()
                    .map(|row| {
                        row.heading.is_none() && storage.is_bookmarked(&row.url).unwrap_or(false)
                    })
                    .collect(),
                PlaceView::Bookmarks => vec![false; rows.len()],
            };
            (rows, marked)
        };
        let mut leading: Vec<AnyElement> = Vec::new();
        if view == PlaceView::Bookmarks {
            if let Some(editor) = self.bookmark_editor_panel(cx) {
                leading.push(editor);
            }
            if let Some(bar) = self.bookmark_tag_bar(filter, cx) {
                leading.push(bar);
            }
        }
        if rows.is_empty() && leading.is_empty() {
            return None;
        }
        let hovered = self.hovered_place;

        let mut children: Vec<AnyElement> = Vec::with_capacity(rows.len() + leading.len());
        children.extend(leading);
        for (index, row) in rows.iter().enumerate() {
            if let Some(heading) = &row.heading {
                children.push(
                    div()
                        .id(("place-heading", index))
                        .pt(px(10.))
                        .pb(px(4.))
                        .px(px(9.))
                        .text_size(px(13.))
                        .text_color(rgb(text_dim()))
                        .child(heading.clone())
                        .into_any_element(),
                );
                continue;
            }

            let url = row.url.clone();
            let tag_label = row
                .tags
                .iter()
                .take(3)
                .map(|tag| format!("#{tag}"))
                .collect::<Vec<_>>()
                .join(" ");
            let mut entry = div()
                .id(("place", index))
                .relative()
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(16.))
                .h(px(40.))
                .px(px(9.))
                .pr(px(30.))
                .hover(|style| style.bg(rgb(hover_bg())))
                .on_hover(cx.listener(move |shell, is_hovered: &bool, _window, cx| {
                    let target = if *is_hovered { Some(index) } else { None };
                    if shell.hovered_place != target {
                        shell.hovered_place = target;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener({
                    let url = url.clone();
                    move |shell, _, _window, cx| shell.commit_location(&url, cx)
                }));
            if marked[index] {
                entry = entry.child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(text_dim()))
                        .child("★"),
                );
            }
            entry = entry
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .text_size(px(15.))
                        .child(row.title.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .text_size(px(13.))
                        .text_color(rgb(text_dim()))
                        .child(url.clone()),
                );
            if !tag_label.is_empty() {
                entry = entry.child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(rgb(text_dim()))
                        .child(tag_label),
                );
            }
            if hovered == Some(index) && view == PlaceView::Bookmarks {
                let edit_url = url.clone();
                entry = entry.child(
                    div()
                        .id(("place-edit", index))
                        .absolute()
                        .right(px(30.))
                        .top(px(10.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(20.))
                        .rounded(px(4.))
                        .text_size(px(13.))
                        .text_color(rgb(text_dim()))
                        .hover(|style| style.bg(rgb(row_hover())))
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            cx.stop_propagation();
                            shell.open_bookmark_editor(&edit_url, window, cx);
                        }))
                        .child("✎"),
                );
            }
            if hovered == Some(index) {
                entry = entry.child(
                    div()
                        .id(("place-delete", index))
                        .absolute()
                        .right(px(6.))
                        .top(px(10.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(20.))
                        .rounded(px(4.))
                        .text_size(px(14.))
                        .text_color(rgb(text_dim()))
                        .hover(|style| style.bg(rgb(row_hover())))
                        .on_click(cx.listener(move |shell, _, _window, cx| {
                            cx.stop_propagation();
                            shell.remove_place_entry(view, &url, cx);
                        }))
                        .child("×"),
                );
            }
            children.push(entry.into_any_element());
        }

        Some(
            div()
                .absolute()
                .top(px(TITLEBAR_HEIGHT))
                .left_0()
                .right_0()
                .bg(rgb(page_bg()))
                .border_b_1()
                .border_color(rgb(border()))
                .pt(px(4.))
                .pb(px(8.))
                .pl(px(52.))
                .pr(px(16.))
                .occlude()
                .children(children)
                .into_any_element(),
        )
    }
}
