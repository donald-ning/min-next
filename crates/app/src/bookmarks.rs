//! `!bookmarks` tag filters and the inline bookmark editor
//! (`js/searchbar/bookmarkManager.js`, `bookmarkEditor.js`).

use crate::Shell;
use crate::suggestions::parse_tag_filter;
use crate::types::*;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Sizable, Size};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, FontWeight, Window, div, px, rgb};

/// How long an import/export result stays visible above the bookmark rows.
pub(crate) const BOOKMARK_STATUS_MS: u64 = 4000;

impl Shell {
    /// Opens the inline tag editor for a bookmark row.
    pub(crate) fn set_bookmark_status(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.bookmark_status = Some((text.into(), std::time::Instant::now()));
        cx.notify();
    }

    pub(crate) fn expire_bookmark_status(&mut self, cx: &mut Context<Self>) {
        if self
            .bookmark_status
            .as_ref()
            .is_some_and(|(_, shown)| shown.elapsed().as_millis() >= BOOKMARK_STATUS_MS as u128)
        {
            self.bookmark_status = None;
            cx.notify();
        }
    }

    pub(crate) fn open_bookmark_editor(
        &mut self,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(storage) = self.storage.as_ref() else {
            return;
        };
        let Ok(Some(bookmark)) = storage.bookmark(url) else {
            return;
        };
        self.refresh_tag_options();
        self.bookmark_edit = Some(BookmarkEdit {
            url: bookmark.url,
            title: bookmark.title,
            tags: bookmark.tags,
        });
        self.set_page_focus(false);
        window.blur(cx);
        self.tag_input.update(cx, |state, cx| {
            state.set_value("", window, cx);
            state.focus(window, cx);
        });
        cx.notify();
    }

    pub(crate) fn close_bookmark_editor(&mut self, cx: &mut Context<Self>) {
        self.bookmark_edit = None;
        self.hovered_place = None;
        self.pending_focus_input = true;
        cx.notify();
    }

    pub(crate) fn save_bookmark_editor(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.bookmark_edit.clone() else {
            return;
        };
        if let Some(storage) = self.storage.as_ref()
            && let Err(error) = storage.set_bookmark_tags(&edit.url, &edit.tags)
        {
            tracing::debug!("bookmark tags save: {error}");
        }
        tracing::debug!("bookmarks: saved tags for {} {:?}", edit.url, edit.tags);
        self.invalidate_places();
        self.refresh_tag_options();
        self.close_bookmark_editor(cx);
    }

    pub(crate) fn delete_bookmark_editor(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.bookmark_edit.clone() else {
            return;
        };
        if let Some(storage) = self.storage.as_ref()
            && let Err(error) = storage.remove_bookmark(&edit.url)
        {
            tracing::debug!("bookmark delete: {error}");
        }
        self.invalidate_places();
        self.refresh_tag_options();
        self.close_bookmark_editor(cx);
    }

    /// Runs from the pump when the add-tag field submits.
    pub(crate) fn add_tag_from_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.bookmark_edit.as_mut() else {
            return;
        };
        let value = self.tag_input.read(cx).value().to_string();
        let tag = value.trim().trim_start_matches('#').trim();
        if !tag.is_empty()
            && !edit
                .tags
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(tag))
        {
            edit.tags.push(tag.to_string());
        }
        self.tag_input
            .update(cx, |state, cx| state.set_value("", window, cx));
        cx.notify();
    }

    /// Rebuilds the editor suggestion list; called when the editor opens and
    /// after tag mutations, never from `render`.
    pub(crate) fn refresh_tag_options(&mut self) {
        self.bookmark_tag_options = self
            .storage
            .as_ref()
            .and_then(|storage| storage.all_tags().ok())
            .map(|tags| tags.into_iter().map(|(tag, _)| tag).collect())
            .unwrap_or_default();
    }

    /// Starts renaming a tag group from the `!bookmarks` tag bar.
    pub(crate) fn begin_tag_rename(
        &mut self,
        tag: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tag_rename = Some(tag.to_string());
        self.tag_rename_input.update(cx, |state, cx| {
            state.set_value(tag.to_string(), window, cx);
            state.focus(window, cx);
            state.select_all(window, cx);
        });
        cx.notify();
    }

    pub(crate) fn cancel_tag_rename(&mut self, cx: &mut Context<Self>) {
        if self.tag_rename.take().is_some() {
            self.pending_focus_input = true;
            cx.notify();
        }
    }

    pub(crate) fn commit_tag_rename(&mut self, cx: &mut Context<Self>) {
        let Some(from) = self.tag_rename.take() else {
            return;
        };
        let value = self.tag_rename_input.read(cx).value().to_string();
        let to = value.trim().trim_start_matches('#').trim().to_string();
        if !to.is_empty() && !to.eq_ignore_ascii_case(&from) {
            if let Some(storage) = &self.storage
                && let Err(error) = storage.rename_tag(&from, &to)
            {
                tracing::debug!("bookmark tag rename: {error}");
            }
            self.refresh_tag_options();
            self.invalidate_places();
        }
        self.pending_focus_input = true;
        cx.notify();
    }

    /// Deletes a tag from every bookmark (the `!bookmarks` tag bar).
    pub(crate) fn delete_tag_group(&mut self, tag: &str, cx: &mut Context<Self>) {
        if let Some(storage) = &self.storage
            && let Err(error) = storage.delete_tag(tag)
        {
            tracing::debug!("bookmark tag delete: {error}");
        }
        self.refresh_tag_options();
        self.invalidate_places();
        if self
            .tag_rename
            .as_deref()
            .is_some_and(|current| current.eq_ignore_ascii_case(tag))
        {
            self.tag_rename = None;
        }
        cx.notify();
    }

    fn tag_suggestions(&self, selected: &[String]) -> Vec<String> {
        self.bookmark_tag_options
            .iter()
            .filter(|tag| {
                !selected
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(tag))
            })
            .take(5)
            .cloned()
            .collect()
    }

    /// Import/Export toolbar above the `!bookmarks` rows (Min has no
    /// equivalent; this fills the bookmark-manager gap).
    pub(crate) fn bookmark_transfer_bar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let import = div()
            .id("bookmark-import")
            .cursor_pointer()
            .px(px(9.))
            .h(px(24.))
            .flex()
            .items_center()
            .rounded(px(5.))
            .text_size(px(13.))
            .bg(rgb(subtle_bg()))
            .hover(|style| style.bg(rgb(subtle_hover())))
            .on_click(cx.listener(|shell, _, _, cx| shell.import_bookmarks(cx)))
            .child("Import…");
        let export = div()
            .id("bookmark-export")
            .cursor_pointer()
            .px(px(9.))
            .h(px(24.))
            .flex()
            .items_center()
            .rounded(px(5.))
            .text_size(px(13.))
            .bg(rgb(subtle_bg()))
            .hover(|style| style.bg(rgb(subtle_hover())))
            .on_click(cx.listener(|shell, _, _, cx| shell.export_bookmarks(cx)))
            .child("Export…");
        let mut bar = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(9.))
            .py(px(6.))
            .child(import)
            .child(export);
        if let Some((text, _)) = &self.bookmark_status {
            bar = bar.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(text_dim()))
                    .child(text.clone()),
            );
        }
        bar.into_any_element()
    }

    /// Writes all bookmarks as Netscape bookmark HTML.
    pub(crate) fn export_bookmarks(&mut self, cx: &mut Context<Self>) {
        let Some(storage) = self.storage.as_ref() else {
            return;
        };
        let Ok(rows) = storage.list_bookmarks("", &[], usize::MAX) else {
            return;
        };
        let records: Vec<crate::bookmark_io::BookmarkRecord> = rows
            .into_iter()
            .map(|bookmark| crate::bookmark_io::BookmarkRecord {
                url: bookmark.url,
                title: bookmark.title,
                tags: bookmark.tags,
            })
            .collect();
        let html = crate::bookmark_io::export_netscape(&records);
        match crate::save_panel::save_text(&html, "bookmarks.html") {
            Some(path) => {
                tracing::info!("bookmarks: exported {} entries to {path}", records.len());
                self.set_bookmark_status(format!("Exported {} bookmarks", records.len()), cx);
            }
            None => tracing::debug!("bookmarks: export cancelled"),
        }
        cx.notify();
    }

    /// Imports a Netscape bookmark HTML file, merging tags with existing rows.
    pub(crate) fn import_bookmarks(&mut self, cx: &mut Context<Self>) {
        let Some(path) = crate::open_panel::pick_file() else {
            return;
        };
        let html = match std::fs::read_to_string(&path) {
            Ok(html) => html,
            Err(error) => {
                tracing::warn!("bookmarks: cannot read {path}: {error}");
                self.set_bookmark_status("Import failed", cx);
                return;
            }
        };
        let records = crate::bookmark_io::parse_netscape(&html);
        let Some(storage) = self.storage.as_ref() else {
            return;
        };
        let mut imported = 0usize;
        for record in &records {
            if storage
                .add_bookmark(&record.url, &record.title, &record.tags)
                .is_ok()
            {
                imported += 1;
            }
        }
        self.invalidate_places();
        self.refresh_tag_options();
        if records.is_empty() {
            self.set_bookmark_status("No bookmarks found in that file", cx);
        } else {
            self.set_bookmark_status(format!("Imported {imported} bookmarks"), cx);
        }
        cx.notify();
        tracing::info!("bookmarks: imported {imported} entries from {path}");
    }

    /// Inline editor shown above the `!bookmarks` rows.
    pub(crate) fn bookmark_editor_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let edit = self.bookmark_edit.clone()?;
        let suggestions = self.tag_suggestions(&edit.tags);

        let mut chips: Vec<AnyElement> = edit
            .tags
            .iter()
            .map(|tag| removable_tag(tag.clone(), cx))
            .collect();
        chips.push(
            div()
                .h(px(26.))
                .w(px(120.))
                .px(px(6.))
                .rounded(px(5.))
                .bg(rgb(subtle_bg()))
                .flex()
                .items_center()
                .child(
                    Input::new(&self.tag_input)
                        .appearance(false)
                        .bordered(false)
                        .with_size(Size::Small),
                )
                .into_any_element(),
        );

        let suggested: Vec<AnyElement> = suggestions
            .iter()
            .map(|tag| suggested_tag(tag.clone(), cx))
            .collect();

        let mut editor =
            div()
                .id("bookmark-editor")
                .flex()
                .flex_col()
                .gap(px(6.))
                .mx(px(9.))
                .my(px(6.))
                .p(px(10.))
                .rounded(px(7.))
                .border_1()
                .border_color(rgb(border()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .overflow_hidden()
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(edit.title.clone()),
                        )
                        .child(
                            div()
                                .id("bookmark-save")
                                .cursor_pointer()
                                .px(px(8.))
                                .h(px(24.))
                                .flex()
                                .items_center()
                                .rounded(px(5.))
                                .text_size(px(13.))
                                .bg(rgb(subtle_bg()))
                                .hover(|style| style.bg(rgb(subtle_hover())))
                                .on_click(cx.listener(|shell, _, _window, cx| {
                                    shell.save_bookmark_editor(cx)
                                }))
                                .child("Save"),
                        )
                        .child(
                            div()
                                .id("bookmark-delete")
                                .cursor_pointer()
                                .px(px(8.))
                                .h(px(24.))
                                .flex()
                                .items_center()
                                .rounded(px(5.))
                                .text_size(px(13.))
                                .text_color(rgb(text_dim()))
                                .hover(|style| style.bg(rgb(hover_bg())))
                                .on_click(cx.listener(|shell, _, _window, cx| {
                                    shell.delete_bookmark_editor(cx)
                                }))
                                .child("Delete"),
                        ),
                )
                .child(
                    div()
                        .overflow_hidden()
                        .text_size(px(13.))
                        .text_color(rgb(text_dim()))
                        .child(edit.url.clone()),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(5.))
                        .children(chips),
                );
        if !suggested.is_empty() {
            editor = editor.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(5.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(text_dim()))
                            .child("Suggested"),
                    )
                    .children(suggested),
            );
        }
        Some(editor.into_any_element())
    }

    /// Selected `#tag` chips plus tag suggestions under the editor field
    /// (Min's `#bookmark-tag-bar`).
    pub(crate) fn bookmark_tag_bar(
        &self,
        filter: &str,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (text, tags) = parse_tag_filter(filter);
        let suggestions = if text.is_empty() {
            self.tag_suggestions(&tags)
        } else {
            Vec::new()
        };
        if tags.is_empty() && suggestions.is_empty() {
            return None;
        }
        let mut chips: Vec<AnyElement> = tags
            .iter()
            .map(|tag| filter_tag(tag.clone(), &text, &tags, cx))
            .collect();
        chips.extend(
            suggestions
                .into_iter()
                .map(|tag| add_filter_tag(tag, &text, &tags, cx)),
        );
        let mut bar_children: Vec<AnyElement> = Vec::with_capacity(chips.len() + 1);
        if self.tag_rename.is_some() {
            bar_children.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(text_dim()))
                            .child("Rename tag"),
                    )
                    .child(
                        div().w(px(180.)).h(px(24.)).child(
                            Input::new(&self.tag_rename_input)
                                .appearance(false)
                                .bordered(false)
                                .with_size(Size::Small),
                        ),
                    )
                    .into_any_element(),
            );
        }
        bar_children.extend(chips);
        Some(
            div()
                .id("bookmark-tag-bar")
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(5.))
                .px(px(9.))
                .min_h(px(30.))
                .py(px(3.))
                .children(bar_children)
                .into_any_element(),
        )
    }
}

/// `!bookmarks <text> #a #b` phrase, trailing space for more typing.
fn bookmark_phrase(text: &str, tags: &[String]) -> String {
    let mut phrase = String::from("!bookmarks");
    if !text.is_empty() {
        phrase.push(' ');
        phrase.push_str(text);
    }
    for tag in tags {
        phrase.push_str(" #");
        phrase.push_str(tag);
    }
    phrase.push(' ');
    phrase
}

fn removable_tag(tag: String, cx: &mut Context<Shell>) -> AnyElement {
    let label = format!("#{tag}");
    let clicked = tag.clone();
    div()
        .id(format!("edit-tag-{tag}"))
        .cursor_pointer()
        .px(px(7.))
        .h(px(24.))
        .flex()
        .items_center()
        .rounded(px(5.))
        .bg(rgb(subtle_bg()))
        .text_size(px(13.))
        .hover(|style| style.bg(rgb(subtle_hover())))
        .on_click(cx.listener(move |shell, _, _window, cx| {
            if let Some(edit) = shell.bookmark_edit.as_mut() {
                edit.tags
                    .retain(|existing| !existing.eq_ignore_ascii_case(&clicked));
                cx.notify();
            }
        }))
        .child(label)
        .into_any_element()
}

fn suggested_tag(tag: String, cx: &mut Context<Shell>) -> AnyElement {
    let label = format!("#{tag}");
    let clicked = tag.clone();
    div()
        .id(format!("suggest-tag-{tag}"))
        .cursor_pointer()
        .px(px(7.))
        .h(px(24.))
        .flex()
        .items_center()
        .rounded(px(5.))
        .border_1()
        .border_color(rgb(border()))
        .text_size(px(13.))
        .text_color(rgb(text_dim()))
        .hover(|style| style.bg(rgb(hover_bg())))
        .on_click(cx.listener(move |shell, _, _window, cx| {
            if let Some(edit) = shell.bookmark_edit.as_mut()
                && !edit
                    .tags
                    .iter()
                    .any(|existing| existing.eq_ignore_ascii_case(&clicked))
            {
                edit.tags.push(clicked.clone());
                cx.notify();
            }
        }))
        .child(label)
        .into_any_element()
}

fn filter_tag(tag: String, text: &str, tags: &[String], cx: &mut Context<Shell>) -> AnyElement {
    let remaining: Vec<String> = tags
        .iter()
        .filter(|existing| !existing.eq_ignore_ascii_case(&tag))
        .cloned()
        .collect();
    let phrase = bookmark_phrase(text, &remaining);
    div()
        .id(format!("active-tag-{tag}"))
        .cursor_pointer()
        .px(px(7.))
        .h(px(24.))
        .flex()
        .items_center()
        .rounded(px(5.))
        .bg(rgb(subtle_bg()))
        .text_size(px(13.))
        .hover(|style| style.bg(rgb(subtle_hover())))
        .on_click(cx.listener(move |shell, _, window, cx| shell.apply_fill(&phrase, window, cx)))
        .child(format!("#{tag}"))
        .into_any_element()
}

fn add_filter_tag(tag: String, text: &str, tags: &[String], cx: &mut Context<Shell>) -> AnyElement {
    let mut next = tags.to_vec();
    next.push(tag.clone());
    let phrase = bookmark_phrase(text, &next);
    let rename = tag.clone();
    let delete = tag.clone();
    div()
        .id(format!("add-tag-{tag}"))
        .cursor_pointer()
        .px(px(7.))
        .h(px(24.))
        .flex()
        .items_center()
        .gap(px(4.))
        .rounded(px(5.))
        .border_1()
        .border_color(rgb(border()))
        .text_size(px(13.))
        .text_color(rgb(text_dim()))
        .hover(|style| style.bg(rgb(hover_bg())))
        .on_click(cx.listener(move |shell, _, window, cx| shell.apply_fill(&phrase, window, cx)))
        .child(format!("#{tag}"))
        .child(
            div()
                .id(format!("rename-tag-{tag}"))
                .cursor_pointer()
                .px(px(1.))
                .text_size(px(11.))
                .hover(|style| style.text_color(rgb(crate::theme::text())))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    cx.stop_propagation();
                    shell.begin_tag_rename(&rename, window, cx);
                }))
                .child("✎"),
        )
        .child(
            div()
                .id(format!("delete-tag-{tag}"))
                .cursor_pointer()
                .px(px(1.))
                .text_size(px(12.))
                .hover(|style| style.text_color(rgb(crate::theme::text())))
                .on_click(cx.listener(move |shell, _, _window, cx| {
                    cx.stop_propagation();
                    shell.delete_tag_group(&delete, cx);
                }))
                .child("×"),
        )
        .into_any_element()
}
