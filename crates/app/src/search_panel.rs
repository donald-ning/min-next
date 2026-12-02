//! Address/search suggestion panel, bangs autocomplete and places views.

use crate::Shell;
use crate::suggestions::*;
use crate::types::*;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, ObjectFit, Window, div, img, px, rgb};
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
        self.invalidate_places();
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
        self.place_selected = None;
        self.panel_selected = None;
        self.tag_rename = None;
        self.bookmark_edit = None;
        if view == PlaceView::Bookmarks {
            self.refresh_tag_options();
        }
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
        let results = self.suggestions_for(&query);

        let instant = self.current_instant(&query).cloned();
        if results.is_empty() && instant.is_none() {
            return None;
        }
        // The instant card leads the list, so it takes index 0 and every
        // result shifts by one while it is visible.
        let offset = usize::from(instant.is_some());

        let mut rows: Vec<AnyElement> = Vec::new();
        if let Some(answer) = instant {
            let url = answer.url.clone();
            let selected = self.suggest_index == Some(0);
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
                    .when(selected, |this| this.bg(rgb(selection_bg())))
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
            let selected = self.suggest_index == Some(offset + index);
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
                            .child(if suggestion.kind == SuggestionKind::Bang {
                                "!"
                            } else {
                                "⌕"
                            }),
                    )
                    .child(div().text_size(px(15.)).child(suggestion.title.clone()))
            } else {
                let icon = self.suggestion_icon(&suggestion.url);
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
                    .child(icon)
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
            let row = row.when(selected, |this| this.bg(rgb(selection_bg())));
            rows.push(row.into_any_element());
            if selected
                && matches!(
                    suggestion.kind,
                    SuggestionKind::History
                        | SuggestionKind::Bookmark
                        | SuggestionKind::OpenTab
                        | SuggestionKind::TopSite
                )
            {
                let title = if suggestion.title.is_empty() {
                    suggestion.url.clone()
                } else {
                    suggestion.title.clone()
                };
                let url = suggestion.url.clone();
                rows.push(
                    div()
                        .id("suggest-preview")
                        .cursor_pointer()
                        .flex()
                        .gap(px(12.))
                        .px(px(9.))
                        .py(px(8.))
                        .hover(|style| style.bg(rgb(hover_bg())))
                        .on_click(
                            cx.listener(move |shell, _, _window, cx| {
                                shell.commit_location(&url, cx)
                            }),
                        )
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
                                        .child(suggestion.url.clone()),
                                ),
                        )
                        .into_any_element(),
                );
            }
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
        let (command, rows, create, rest) = self.task_bang_options()?;
        let create_index = rows.len();

        let mut children: Vec<AnyElement> = rows
            .into_iter()
            .enumerate()
            .map(|(index, (task_index, name))| {
                let selected = self.panel_selected == Some(index);
                div()
                    .id(("task-bang", index))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(40.))
                    .px(px(9.))
                    .hover(|style| style.bg(rgb(hover_bg())))
                    .when(selected, |this| this.bg(rgb(selection_bg())))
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
            let name = rest.clone();
            let selected = self.panel_selected == Some(create_index);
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
                    .when(selected, |this| this.bg(rgb(selection_bg())))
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
                let selected = self.panel_selected == Some(index);
                div()
                    .id(("bang-row", index))
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(40.))
                    .px(px(9.))
                    .hover(|style| style.bg(rgb(hover_bg())))
                    .when(selected, |this| this.bg(rgb(selection_bg())))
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

    /// Min shows the site's icon on place suggestions; without a cached
    /// favicon it falls back to the site initial on its avatar colour, the
    /// same rule the tab strip uses.
    fn suggestion_icon(&self, url: &str) -> AnyElement {
        if let Some(image) = self.favicon_for(url) {
            return img(image)
                .w(px(16.))
                .h(px(16.))
                .flex_none()
                .object_fit(ObjectFit::Contain)
                .into_any_element();
        }
        if url.starts_with("http") {
            let host = crate::sites::host(url);
            return div()
                .flex_none()
                .size(px(16.))
                .rounded(px(4.))
                .bg(rgb(crate::sites::color(&host)))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(10.))
                .text_color(rgb(0xffffff))
                .child(crate::sites::initial(&host).to_string())
                .into_any_element();
        }
        div().w(px(16.)).into_any_element()
    }

    /// Queries the places list only when the filter, day or data changed.
    pub(crate) fn cached_place_rows(&mut self, view: PlaceView, filter: &str) -> Vec<PlaceRow> {
        let day = now_epoch() / 86_400;
        if let Some(cache) = &self.place_cache
            && cache.view == view
            && cache.filter == filter
            && cache.day == day
            && cache.revision == self.places_revision
        {
            return cache.rows.clone();
        }
        let rows = self
            .storage
            .as_ref()
            .map(|storage| place_rows(view, storage, filter, PLACE_VIEW_LIMIT, now_epoch()))
            .unwrap_or_default();
        self.place_cache = Some(PlaceCache {
            view,
            filter: filter.to_string(),
            day,
            revision: self.places_revision,
            rows: rows.clone(),
        });
        rows
    }
}
