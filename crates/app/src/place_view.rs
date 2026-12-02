//! History/bookmark place views.

use crate::Shell;
use crate::suggestions::*;
use crate::types::*;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, div, px, rgb};

impl Shell {
    /// Min's `!history` / `!bookmarks` lists (`historyViewer.js`,
    /// `bookmarkManager.js`): relative-date headings, title + URL rows, a hover
    /// delete button and click-to-open.
    pub(crate) fn place_view_panel(
        &mut self,
        view: PlaceView,
        filter: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let rows = self.cached_place_rows(view, filter);
        let marked = {
            self.storage.as_ref()?;
            match view {
                PlaceView::History => rows
                    .iter()
                    .map(|row| row.heading.is_none() && self.bookmark_urls.contains(&row.url))
                    .collect::<Vec<_>>(),
                PlaceView::Bookmarks => vec![false; rows.len()],
            }
        };
        let mut leading: Vec<AnyElement> = Vec::new();
        if view == PlaceView::Bookmarks {
            leading.push(self.bookmark_transfer_bar(cx));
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
        let selected = self.place_selected;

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
                .when(selected == Some(index), |this| this.bg(rgb(selection_bg())))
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
                        .min_w(px(0.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(15.))
                        .child(row.title.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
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
                .child(
                    div()
                        .id("place-rows")
                        .max_h(px(420.))
                        .overflow_y_scroll()
                        .track_scroll(&self.place_scroll)
                        .flex()
                        .flex_col()
                        .children(children),
                )
                .into_any_element(),
        )
    }
}
