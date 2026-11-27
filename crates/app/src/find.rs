//! Find-in-page state and the find bar UI.

use crate::Shell;
use crate::chrome::icon_button;
use crate::types::*;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Sizable, Size};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Window, div, px, rgb};

impl Shell {
    /// Min's Cmd+F / Edit → Find (`js/findinpage.js`): focus the field, select
    /// the old query and re-run it on the active tab.
    pub(crate) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode == Mode::Search {
            self.mode = Mode::Tabs;
            self.query.clear();
        }
        self.menu_open = false;
        self.palette_open = false;
        self.settings_open = false;
        self.overlay = false;
        let tab = self.active_tab().id;
        if self.find_tab != Some(tab) {
            self.find_tab = Some(tab);
        }
        // Min clears the counter until the new search reports back.
        self.find_matches = 0;
        self.find_active = 0;
        self.find_open = true;
        self.set_page_focus(false);
        window.blur(cx);
        self.find_input.update(cx, |state, cx| {
            state.focus(window, cx);
            state.select_all(window, cx);
        });
        if !self.find_query.is_empty() {
            self.push_find(true, true);
        }
        cx.notify();
    }

    pub(crate) fn close_find(&mut self, cx: &mut Context<Self>) {
        if !self.find_open {
            return;
        }
        self.push_stop_find(true);
        self.set_page_focus(true);
        self.find_open = false;
        self.find_tab = None;
        self.find_matches = 0;
        self.find_active = 0;
        cx.notify();
    }

    pub(crate) fn push_find(&mut self, forward: bool, fresh: bool) {
        let Some(tab) = self.find_tab else {
            return;
        };
        self.commands.borrow_mut().push(Command::Find {
            tab,
            query: self.find_query.clone(),
            forward,
            find_next: !fresh,
        });
    }

    pub(crate) fn push_stop_find(&mut self, keep_selection: bool) {
        let Some(tab) = self.find_tab else {
            return;
        };
        self.commands.borrow_mut().push(Command::StopFind {
            tab,
            keep_selection,
        });
    }

    pub(crate) fn find_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        if !self.find_open {
            return;
        }
        self.push_find(forward, false);
        cx.notify();
    }

    /// Min `followLink`: activate the current find match by clicking its link.
    pub(crate) fn follow_find_link(&mut self, cx: &mut Context<Self>) {
        if !self.find_open || self.find_query.is_empty() {
            return;
        }
        let ordinal = self.find_active.max(1);
        let code = follow_link_script(&self.find_query, ordinal);
        self.commands.borrow_mut().push(Command::ExecuteScript {
            tab: self.active_tab().id,
            code,
        });
        self.close_find(cx);
    }

    /// Min's `#findinpage-bar` (`css/findinpage.css`): full-width 35 px row over
    /// the page with the query field, match counter, prev/next and close.
    pub(crate) fn find_bar(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.find_open {
            return None;
        }
        let matches = self.find_matches;
        // Chromium reports 0 as the active ordinal for a fresh search until the
        // next/previous step; Min's counter always shows a 1-based match.
        let counter = find_counter(matches, self.find_active);
        Some(
            div()
                .id("find-bar")
                .absolute()
                .top(px(CHROME_HEIGHT))
                .left_0()
                .right_0()
                .h(px(36.))
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(8.))
                .bg(rgb(page_bg()))
                .border_b_1()
                .border_color(rgb(border()))
                .occlude()
                .child(
                    div().flex().flex_1().items_center().child(
                        Input::new(&self.find_input)
                            .appearance(false)
                            .bordered(false)
                            .with_size(Size::Small),
                    ),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(13.))
                        .text_color(rgb(text_dim()))
                        .child(counter),
                )
                .child(
                    icon_button("find-prev", "↑")
                        .size(px(28.))
                        .text_size(px(16.))
                        .on_click(cx.listener(|shell, _, _window, cx| shell.find_step(false, cx))),
                )
                .child(
                    icon_button("find-next", "↓")
                        .size(px(28.))
                        .text_size(px(16.))
                        .on_click(cx.listener(|shell, _, _window, cx| shell.find_step(true, cx))),
                )
                .child(
                    icon_button("find-close", "×")
                        .size(px(28.))
                        .text_size(px(16.))
                        .on_click(cx.listener(|shell, _, _window, cx| shell.close_find(cx))),
                )
                .into_any_element(),
        )
    }
}

/// JS that selects the ordinal-th text match and clicks its nearest link.
pub(crate) fn follow_link_script(query: &str, ordinal: i32) -> String {
    let query = serde_json::to_string(query).unwrap_or_else(|_| "\"\"".into());
    format!(
        r#"(() => {{
  const needle = ({query}).toLocaleLowerCase();
  if (!needle) return;
  const walker = document.createTreeWalker(document.body || document.documentElement, NodeFilter.SHOW_TEXT);
  let seen = 0, node;
  while ((node = walker.nextNode())) {{
    const text = node.nodeValue || '';
    const lower = text.toLocaleLowerCase();
    let from = 0;
    for (let at = lower.indexOf(needle, from); at >= 0; at = lower.indexOf(needle, from)) {{
      seen += 1;
      if (seen === {ordinal}) {{
        const range = document.createRange();
        range.setStart(node, at);
        range.setEnd(node, at + needle.length);
        const selection = window.getSelection();
        selection.removeAllRanges();
        selection.addRange(range);
        const link = node.parentElement && node.parentElement.closest('a');
        if (link) {{ link.click(); console.log('min-next follow-link: clicked'); }}
        else console.log('min-next follow-link: selected');
        return;
      }}
      from = at + Math.max(1, needle.length);
    }}
  }}
  console.log('min-next follow-link: not found');
}})();"#
    )
}

#[cfg(test)]
mod tests {
    use super::follow_link_script;

    #[test]
    fn follow_link_script_escapes_the_query() {
        let script = follow_link_script("a\"b", 2);
        assert!(script.contains(r#""a\"b""#));
        assert!(script.contains("seen === 2"));
        assert!(script.contains("closest('a')"));
    }
}

/// Min's find counter: Chromium reports active=0 before the first selection.
pub(crate) fn find_counter(matches: i32, active: i32) -> String {
    let active = if matches > 0 { active.max(1) } else { 0 };
    if matches == 1 {
        format!("{active} of {matches} match")
    } else {
        format!("{active} of {matches} matches")
    }
}

#[cfg(test)]
mod counter_tests {
    use super::find_counter;

    #[test]
    fn find_counter_clamps_initial_zero() {
        assert_eq!(find_counter(3, 0), "1 of 3 matches");
        assert_eq!(find_counter(3, 2), "2 of 3 matches");
        assert_eq!(find_counter(1, 0), "1 of 1 match");
        assert_eq!(find_counter(0, 0), "0 of 0 matches");
    }
}
