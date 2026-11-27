//! Pure Min Browser rules, extracted so they can be tested without a window.
//!
//! Sources: `js/tabState/tab.js` (`add`, `destroy`), `js/browserUI.js`
//! (`addTab`, `closeTab`, `addTask`) at revision `ef39979`.

/// Min `TabList.add`: a new tab is inserted immediately after the selected
/// tab (`splice(getSelectedIndex() + 1, 0, newTab)`).
pub(crate) fn insert_after(selected: usize, len: usize) -> usize {
    (selected + 1).min(len)
}

/// Min `closeTab`: after removing `closed`, select the tab to its left; when
/// there is none, select the tab that moved into its place (the right one).
pub(crate) fn selected_after_close(selected: usize, closed: usize, len_before: usize) -> usize {
    let remaining = len_before.saturating_sub(1);
    if remaining == 0 {
        return 0;
    }
    if closed < selected {
        selected - 1
    } else if closed == selected {
        selected.saturating_sub(1)
    } else {
        selected.min(remaining)
    }
}

/// Min `addTab`: opening a URL/private tab in the foreground destroys the
/// current empty tab first.
/// Min `startupTabOption` (default 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartupPlan {
    /// No saved workspace.
    Fresh,
    /// 1: reopen the last selected task.
    Reopen,
    /// 2: open a new task and keep the saved tabs in the background.
    KeepOld,
    /// 3: discard the saved tabs and start a new task.
    DiscardOld,
}

pub(crate) fn startup_plan(option: u8, has_workspace: bool) -> StartupPlan {
    if !has_workspace {
        return StartupPlan::Fresh;
    }
    match option {
        1 => StartupPlan::Reopen,
        3 => StartupPlan::DiscardOld,
        _ => StartupPlan::KeepOld,
    }
}

/// Min `shift+option+mod+N`: select the Nth non-collapsed task.
pub(crate) fn task_number_index(collapsed: &[bool], number: usize) -> Option<usize> {
    if number == 0 {
        return None;
    }
    collapsed
        .iter()
        .enumerate()
        .filter(|(_, collapsed)| !**collapsed)
        .nth(number - 1)
        .map(|(index, _)| index)
}

pub(crate) fn replaces_blank(
    current_url: &str,
    current_private: bool,
    new_url: Option<&str>,
    new_private: bool,
    open_in_background: bool,
) -> bool {
    let new_has_url = new_url.is_some_and(|url| !url.is_empty());
    !open_in_background
        && current_url.is_empty()
        && ((!current_private && new_private) || new_has_url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_tabs_insert_after_the_selected_tab() {
        assert_eq!(insert_after(0, 0), 0);
        assert_eq!(insert_after(0, 1), 1);
        assert_eq!(insert_after(1, 3), 2);
        assert_eq!(insert_after(2, 3), 3);
        assert_eq!(insert_after(5, 2), 2, "clamped to the end");
    }

    #[test]
    fn closing_selects_left_then_right() {
        assert_eq!(selected_after_close(1, 1, 3), 0);
        assert_eq!(selected_after_close(2, 2, 3), 1);
        assert_eq!(selected_after_close(0, 0, 3), 0, "first tab: next");
        assert_eq!(selected_after_close(2, 0, 3), 1, "inactive before");
        assert_eq!(selected_after_close(0, 2, 3), 0, "inactive after");
        assert_eq!(selected_after_close(0, 0, 1), 0, "last tab removed");
    }

    #[test]
    fn startup_option_selects_the_min_plan() {
        assert_eq!(startup_plan(2, false), StartupPlan::Fresh);
        assert_eq!(startup_plan(1, false), StartupPlan::Fresh);
        assert_eq!(startup_plan(1, true), StartupPlan::Reopen);
        assert_eq!(startup_plan(2, true), StartupPlan::KeepOld);
        assert_eq!(startup_plan(9, true), StartupPlan::KeepOld);
        assert_eq!(startup_plan(3, true), StartupPlan::DiscardOld);
    }

    #[test]
    fn task_numbers_skip_collapsed_tasks() {
        assert_eq!(task_number_index(&[false, false, false], 1), Some(0));
        assert_eq!(task_number_index(&[false, false, false], 3), Some(2));
        assert_eq!(task_number_index(&[false, true, false], 2), Some(2));
        assert_eq!(task_number_index(&[true, true], 1), None);
        assert_eq!(task_number_index(&[false], 2), None);
        assert_eq!(task_number_index(&[false], 0), None);
    }

    #[test]
    fn foreground_url_or_private_replaces_a_blank_tab() {
        assert!(replaces_blank(
            "",
            false,
            Some("https://a.example"),
            false,
            false
        ));
        assert!(replaces_blank("", false, None, true, false));
        assert!(
            !replaces_blank("", true, None, true, false),
            "private blank stays for another private tab"
        );
        assert!(!replaces_blank(
            "https://a.example",
            false,
            Some("https://b.example"),
            false,
            false
        ));
        assert!(
            !replaces_blank("", false, Some("https://a.example"), false, true),
            "background tabs never replace"
        );
    }
}
